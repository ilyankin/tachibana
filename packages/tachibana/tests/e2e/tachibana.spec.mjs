import { expect, test } from "@playwright/test";

const HARNESS = "/tests/e2e/harness.html";

async function openHarness(page) {
  await page.goto(HARNESS);
  await page.waitForFunction(() => window.__harnessReady === true);
}

test("OPFS persistence, import progress, lookup, resources, CRUD, and structured errors", async ({
  page,
}) => {
  const dir = `e2e-persist-${Date.now()}`;
  await openHarness(page);

  const first = await page.evaluate(async (directory) => {
    const db = await window.Tachibana.open({ directory });
    const phases = [];
    const installed = await db.install(window.makeYomitanZip("JMDict Mini"), {
      onProgress: (p) => phases.push(p.phase),
    });

    // Duplicate import throws typed TachibanaError with AlreadyInstalled + conflict.
    let dupCode = null;
    let dupConflictId = null;
    try {
      await db.install(window.makeYomitanZip("JMDict Mini"));
    } catch (err) {
      if (err instanceof window.TachibanaError) {
        dupCode = err.code;
        dupConflictId = err.conflict?.dictionary_id ?? null;
      }
    }

    // UTF-16 emoji tap lookup ("😀" is 2 UTF-16 code units).
    const cards = await db.lookupReaderCards({ text: "😀食べました", position: 2 });
    const cssBytes = await db.loadResource(installed.snapshot_id, "styles.css");
    const cssText = cssBytes ? new TextDecoder().decode(cssBytes) : null;

    await db.rename(installed.dictionary_id, "My Mini Dict");
    await db.setEnabled(installed.dictionary_id, false);
    const disabledCards = await db.lookupReaderCards({ text: "食べました", position: 0 });
    await db.setEnabled(installed.dictionary_id, true);
    const verified = await db.verifyIntegrity();
    const list = await db.list();

    const isLeader = db.isLeader;
    await db.close();
    return {
      isLeader,
      phases,
      dupCode,
      dupConflictId,
      installedId: installed.dictionary_id,
      topTerm: cards.cards[0]?.word.term ?? null,
      cssText,
      disabledCount: disabledCards.cards.length,
      verified: String(verified),
      customTitle: list[0]?.custom_title ?? null,
    };
  }, dir);

  expect(first.isLeader).toBe(true);
  expect(first.phases).toContain("Done");
  expect(first.dupCode).toBe("AlreadyInstalled");
  expect(first.dupConflictId).toBe(first.installedId);
  expect(first.topTerm).toBe("食べる");
  expect(first.cssText).toBe("body { color: #111; }");
  expect(first.disabledCount).toBe(0);
  expect(first.verified).toBe("1");
  expect(first.customTitle).toBe("My Mini Dict");

  // Reload the page completely and verify OPFS persisted the dictionary.
  await page.reload();
  await page.waitForFunction(() => window.__harnessReady === true);

  const afterReload = await page.evaluate(async (directory) => {
    const db = await window.Tachibana.open({ directory });
    const list = await db.list();
    const cards = await db.lookupReaderCards({ text: "猫です", position: 0 });
    await db.delete(list[0].dictionary_id);
    const remaining = await db.list();
    await db.close();
    return {
      persistedCount: list.length,
      persistedTitle: list[0]?.custom_title ?? null,
      topTerm: cards.cards[0]?.word.term ?? null,
      remainingCount: remaining.length,
    };
  }, dir);

  expect(afterReload.persistedCount).toBe(1);
  expect(afterReload.persistedTitle).toBe("My Mini Dict");
  expect(afterReload.topTerm).toBe("猫");
  expect(afterReload.remainingCount).toBe(0);
});

test("OPFS sahpool auto-scales capacity cleanly past 10 dictionaries", async ({ page }) => {
  const dir = `e2e-scale-${Date.now()}`;
  await openHarness(page);

  const result = await page.evaluate(async (directory) => {
    const db = await window.Tachibana.open({ directory, initialCapacity: 8 });
    const ids = [];
    for (let i = 0; i < 10; i++) {
      const zip = window.makeYomitanZip(`Dict ${i}`, [
        [`語${i}`, "ご", null, "", 0, [`meaning ${i}`], i + 1, ""],
      ]);
      const installed = await db.install(zip);
      ids.push(installed.dictionary_id);
    }
    const status = await db.status();
    await db.setOrder([...ids].reverse());
    const ordered = await db.list();
    const hit = await db.lookupExact({ query: "語9" });
    await db.close();
    return {
      count: ordered.length,
      firstTitle: ordered[0]?.title ?? null,
      poolCapacity: status.pool_capacity,
      hitTerm: hit.hits[0]?.term ?? null,
    };
  }, dir);

  expect(result.count).toBe(10);
  expect(result.firstTitle).toBe("Dict 9");
  expect(result.poolCapacity).toBeGreaterThanOrEqual(12);
  expect(result.hitTerm).toBe("語9");
});

test("multi-tab BroadcastChannel proxy, change events, and seamless leader failover", async ({
  context,
}) => {
  const dir = `e2e-multitab-${Date.now()}`;
  const tab1 = await context.newPage();
  const tab2 = await context.newPage();
  await openHarness(tab1);
  await openHarness(tab2);

  // Open Tab 1 first so it becomes the leader.
  const tab1Leader = await tab1.evaluate(async (directory) => {
    window.__db = await window.Tachibana.open({ directory });
    return window.__db.isLeader;
  }, dir);
  expect(tab1Leader).toBe(true);

  // Open Tab 2 on the same OPFS directory: must join as follower without OPFS lock conflict.
  const tab2Leader = await tab2.evaluate(async (directory) => {
    window.__changes = [];
    window.__db = await window.Tachibana.open({ directory });
    window.__db.onChange((ev) => window.__changes.push(ev.reason));
    return window.__db.isLeader;
  }, dir);
  expect(tab2Leader).toBe(false);

  // Tab 1 installs a dictionary; Tab 2 receives onChange and queries it via BroadcastChannel.
  await tab1.evaluate(async () => {
    await window.__db.install(window.makeYomitanZip("Tab1 Dict"));
  });

  const tab2Query = await tab2.evaluate(async () => {
    const cards = await window.__db.lookupReaderCards({ text: "食べました", position: 0 });
    return {
      term: cards.cards[0]?.word.term ?? null,
      changes: window.__changes,
    };
  });
  expect(tab2Query.term).toBe("食べる");
  expect(tab2Query.changes).toContain("install");

  // Follower Tab 2 installs a second dictionary (proxied as Blob to Leader Tab 1).
  await tab2.evaluate(async () => {
    const zip = window.makeYomitanZip("Tab2 Dict", [
      ["犬", "いぬ", null, "", 0, ["dog"], 1, ""],
    ]);
    await window.__db.install(zip);
  });

  const tab1ListCount = await tab1.evaluate(async () => (await window.__db.list()).length);
  expect(tab1ListCount).toBe(2);

  // Close Tab 1 abruptly: browser releases its Web Lock and Tab 2 must promote to leader seamlessly.
  await tab1.close();

  await tab2.waitForFunction(() => window.__db.isLeader === true, undefined, { timeout: 10_000 });
  const afterFailover = await tab2.evaluate(async () => {
    const isLeader = window.__db.isLeader;
    const list = await window.__db.list();
    const dog = await window.__db.lookupReaderCards({ text: "犬が走る", position: 0 });
    await window.__db.close();
    return {
      isLeader,
      count: list.length,
      dogTerm: dog.cards[0]?.word.term ?? null,
    };
  });

  expect(afterFailover.isLeader).toBe(true);
  expect(afterFailover.count).toBe(2);
  expect(afterFailover.dogTerm).toBe("犬");
});

test("memory storage mode and Sudachi error resilience", async ({ page }) => {
  await openHarness(page);

  const res = await page.evaluate(async () => {
    const db = await window.Tachibana.open({ storage: "memory" });
    await db.install(window.makeYomitanZip("MemDict"));

    // Invalid Sudachi bytes reject with ContextAnalysis and do not corrupt the engine.
    let sudachiErrCode = null;
    try {
      await db.installSudachi(new Uint8Array([1, 2, 3, 4]));
    } catch (err) {
      if (err instanceof window.TachibanaError) {
        sudachiErrCode = err.code;
      }
    }

    const status = await db.status();
    const cards = await db.lookupReaderCards({ text: "食べました", position: 0 });
    const hasCached = await db.hasCachedSudachi();
    await db.close();
    return {
      storage: status.storage,
      hasSudachi: status.has_sudachi,
      sudachiErrCode,
      term: cards.cards[0]?.word.term ?? null,
      hasCached,
    };
  });

  expect(res.storage).toBe("memory");
  expect(res.hasSudachi).toBe(false);
  expect(res.sudachiErrCode).toBe("ContextAnalysis");
  expect(res.term).toBe("食べる");
  expect(res.hasCached).toBe(false);
});

test("optional Sudachi OPFS cache, chunked streaming, and contextual analysis", async ({ page }) => {
  test.skip(
    !process.env.TACHIBANA_SUDACHI_DICTIONARY,
    "Set TACHIBANA_SUDACHI_DICTIONARY to run real Sudachi browser E2E",
  );
  const dir = `e2e-sudachi-${Date.now()}`;
  await openHarness(page);

  const first = await page.evaluate(async (directory) => {
    const db = await window.Tachibana.open({ directory });
    const phases = [];
    const status = await db.installSudachi("/__sudachi.dic", {
      onProgress: (p) => phases.push(p.phase),
    });
    const tokens = await db.analyzeText({ text: "国家公務員です" });
    const cached = await db.hasCachedSudachi();
    await db.close();
    return {
      hasSudachi: status.has_sudachi,
      sudachiBytes: Number(status.sudachi_bytes),
      phases,
      tokenCount: tokens.tokens.length,
      cached,
    };
  }, dir);

  expect(first.hasSudachi).toBe(true);
  expect(first.sudachiBytes).toBeGreaterThan(1_000_000);
  expect(first.phases).toContain("done");
  expect(first.tokenCount).toBeGreaterThan(0);
  expect(first.cached).toBe(true);

  // Reload and load directly from OPFS cache without network.
  await page.reload();
  await page.waitForFunction(() => window.__harnessReady === true);

  const second = await page.evaluate(async (directory) => {
    const db = await window.Tachibana.open({ directory });
    const status = await db.loadCachedSudachi();
    const tokens = await db.analyzeText({ text: "国家公務員です" });
    await db.unloadSudachi();
    const afterUnload = await db.status();
    await db.deleteSudachi();
    const cachedAfterDelete = await db.hasCachedSudachi();
    await db.close();
    return {
      hasSudachi: status.has_sudachi,
      tokenCount: tokens.tokens.length,
      hasAfterUnload: afterUnload.has_sudachi,
      cachedAfterDelete,
    };
  }, dir);

  expect(second.hasSudachi).toBe(true);
  expect(second.tokenCount).toBeGreaterThan(0);
  expect(second.hasAfterUnload).toBe(false);
  expect(second.cachedAfterDelete).toBe(false);
});
