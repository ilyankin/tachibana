import { expect, test } from "./fixtures.mjs";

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

    // UTF-16 emoji lookup ("😀" is 2 UTF-16 code units).
    const loaded = await db.lookupWords({ text: "😀食べました", position: 2 });
    const cssBytes = await db.loadResource(installed.snapshot_id, "styles.css");
    const cssText = cssBytes ? new TextDecoder().decode(cssBytes) : null;

    await db.rename(installed.dictionary_id, "My Mini Dict");
    await db.setEnabled(installed.dictionary_id, false);
    const disabledLoaded = await db.lookupWords({ text: "食べました", position: 0 });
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
      topTerm: loaded.words[0]?.term ?? null,
      cssText,
      disabledCount: disabledLoaded.words.length,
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
    const loaded = await db.lookupWords({ text: "猫です", position: 0 });
    await db.delete(list[0].dictionary_id);
    const remaining = await db.list();
    await db.close();
    return {
      persistedCount: list.length,
      persistedTitle: list[0]?.custom_title ?? null,
      topTerm: loaded.words[0]?.term ?? null,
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
    const loaded = await window.__db.lookupWords({ text: "食べました", position: 0 });
    window.__resolvedOnTab1 = await window.__db.resolve({ text: "食べました", position: 0 });
    return {
      term: loaded.words[0]?.term ?? null,
      changes: window.__changes,
      resolvedTerm: window.__resolvedOnTab1.words[0]?.term ?? null,
    };
  });
  expect(tab2Query.term).toBe("食べる");
  expect(tab2Query.resolvedTerm).toBe("食べる");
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
    let staleFailoverCode = null;
    try {
      await window.__db.loadSelected({
        resolutionId: window.__resolvedOnTab1.resolution_id,
        wordIds: [window.__resolvedOnTab1.words[0].id],
        requestId: 501n,
      });
    } catch (err) {
      if (err instanceof window.TachibanaError) {
        staleFailoverCode = err.code;
      }
    }
    const dog = await window.__db.lookupWords({ text: "犬が走る", position: 0 });
    await window.__db.close();
    return {
      isLeader,
      count: list.length,
      staleFailoverCode,
      dogTerm: dog.words[0]?.term ?? null,
    };
  });

  expect(afterFailover.isLeader).toBe(true);
  expect(afterFailover.count).toBe(2);
  expect(afterFailover.staleFailoverCode).toBe("ForeignResolution");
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
    const loaded = await db.lookupWords({ text: "食べました", position: 0 });
    const hasCached = await db.hasCachedSudachi();
    await db.close();
    return {
      storage: status.storage,
      contractSchemaVersion: status.contract_schema_version,
      hasSudachi: status.has_sudachi,
      sudachiErrCode,
      term: loaded.words[0]?.term ?? null,
      hasCached,
    };
  });

  expect(res.storage).toBe("memory");
  expect(res.contractSchemaVersion).toBe(2);
  expect(res.hasSudachi).toBe(false);
  expect(res.sudachiErrCode).toBe("ContextAnalysis");
  expect(res.term).toBe("食べる");
  expect(res.hasCached).toBe(false);
});

test("v2 resolve, subset load, release, reconfiguration, and worker restart on mixed Unicode fixture", async ({
  page,
}) => {
  await openHarness(page);

  const res = await page.evaluate(async () => {
    const db = await window.Tachibana.open({ storage: "memory" });
    const installed = await db.install(
      window.makeYomitanZip("UnicodeV2", [
        ["生", "せい", null, "", 10, ["life"], 1, ""],
        ["生", "しょう", null, "", 5, ["birth"], 2, ""],
        ["生", "なま", null, "", 1, ["raw"], 3, ""],
      ]),
    );

    const requestId = 18446744073709551615n;
    const resolved = await db.resolve({
      text: "🍡生",
      position: 2,
      requestId,
    });

    // Reordered and duplicated word IDs collapse into selection order [0, 2].
    const subset = await db.loadSelected({
      resolutionId: resolved.resolution_id,
      wordIds: [resolved.words[2].id, resolved.words[0].id, resolved.words[0].id],
      requestId,
    });
    const emptySubset = await db.loadSelected({
      resolutionId: resolved.resolution_id,
      wordIds: [],
      requestId: 9n,
    });
    const eager = await db.lookupWords({
      text: "🍡生",
      position: 2,
      requestId,
    });

    // Idempotent release invalidates subsequent subset loads.
    await db.releaseResolution(resolved.resolution_id);
    await db.releaseResolution(resolved.resolution_id);
    let staleCode = null;
    let staleReqId = null;
    try {
      await db.loadSelected({
        resolutionId: resolved.resolution_id,
        wordIds: [resolved.words[0].id],
        requestId: 77n,
      });
    } catch (err) {
      if (err instanceof window.TachibanaError) {
        staleCode = err.code;
        staleReqId = String(err.requestId);
      }
    }

    // Reconfiguring the dictionary invalidates live handles with ForeignResolution.
    const beforeReconfig = await db.resolve({ text: "🍡生", position: 2 });
    await db.setEnabled(installed.dictionary_id, true);
    let reconfigCode = null;
    try {
      await db.loadSelected({
        resolutionId: beforeReconfig.resolution_id,
        wordIds: [beforeReconfig.words[0].id],
        requestId: 78n,
      });
    } catch (err) {
      if (err instanceof window.TachibanaError) {
        reconfigCode = err.code;
      }
    }

    // Restarting the worker invalidates handles bound to the old worker generation.
    const beforeRestart = await db.resolve({ text: "🍡生", position: 2 });
    await db.cancelImport();
    let restartCode = null;
    try {
      await db.loadSelected({
        resolutionId: beforeRestart.resolution_id,
        wordIds: [beforeRestart.words[0].id],
        requestId: 79n,
      });
    } catch (err) {
      if (err instanceof window.TachibanaError) {
        restartCode = err.code;
      }
    }

    await db.close();
    return {
      schemaVersion: resolved.schema_version,
      requestId: String(resolved.request_id),
      resolvedPos: resolved.decision.resolved_position,
      outcome: resolved.decision.outcome,
      contextStatus: resolved.decision.context_status,
      wordCount: resolved.words.length,
      subsetReadings: subset.words.map((w) => w.details.reading),
      eagerMatchesFirst: subset.words[0].details.reading === eager.words[0].reading,
      eagerMatchesThird: subset.words[1].details.reading === eager.words[2].reading,
      emptyCount: emptySubset.words.length,
      emptyKeepsHighlight:
        JSON.stringify(emptySubset.decision.highlight) ===
        JSON.stringify(resolved.decision.highlight),
      staleCode,
      staleReqId,
      reconfigCode,
      restartCode,
    };
  });

  expect(res.schemaVersion).toBe(2);
  expect(res.requestId).toBe("18446744073709551615");
  expect(res.resolvedPos).toEqual({ utf8: 4, utf16: 2 });
  expect(res.outcome).toBe("Found");
  expect(res.contextStatus).toBe("Unavailable");
  expect(res.wordCount).toBe(3);
  expect(res.subsetReadings).toEqual(["せい", "なま"]);
  expect(res.eagerMatchesFirst).toBe(true);
  expect(res.eagerMatchesThird).toBe(true);
  expect(res.emptyCount).toBe(0);
  expect(res.emptyKeepsHighlight).toBe(true);
  expect(res.staleCode).toBe("StaleResolution");
  expect(res.staleReqId).toBe("77");
  expect(res.reconfigCode).toBe("ForeignResolution");
  expect(res.restartCode).toBe("ForeignResolution");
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

/** Runs in the page: term banks 2 to 5 of an archive large enough for import workers. */
async function definePageHelpers(page) {
  await page.evaluate(() => {
    window.largeBanks = () => {
      const banks = {};
      for (let bank = 2; bank <= 5; bank++) {
        const rows = [];
        for (let row = 0; row < 1000; row++) {
          rows.push([`語${bank}x${row}`, "ご", null, "", row, ["meaning ".repeat(50) + row], row, ""]);
        }
        banks[`term_bank_${bank}.json`] = JSON.stringify(rows);
      }
      return banks;
    };
    // The dedicated worker with another idea of what `Worker` is.
    window.workerWith = (code) => {
      const script = new URL("/dist/worker.js", location.href).href;
      const source = `import ${JSON.stringify(script)};\n${code}`;
      return URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
    };
  });
}

test("large archives import with extra workers, and without them when they fail", async ({
  page,
  browserName,
}) => {
  await openHarness(page);
  await definePageHelpers(page);
  let started = 0;
  page.on("worker", () => started++);

  const install = (code) =>
    page.evaluate(async (code) => {
      const db = await window.Tachibana.open({
        storage: "memory",
        workerUrl: code === null ? undefined : window.workerWith(code),
      });
      const phases = new Set();
      const installed = await db.install(window.makeYomitanZip("Large", null, window.largeBanks()), {
        onProgress: (p) => phases.add(p.phase),
      });
      const first = await db.lookupExact({ query: "語2x0" });
      const last = await db.lookupExact({ query: "語5x999" });
      let error = null;
      const broken = window.largeBanks();
      broken["term_bank_4.json"] = '[["語","",null,"",0,["ok"],0,""],5]';
      try {
        await db.install(window.makeYomitanZip("Broken", null, broken));
      } catch (err) {
        error = [err.code, err.message];
      }
      const count = (await db.list()).length;
      await db.close();
      return {
        entries: Number(installed.entry_count),
        terms: [first.hits[0]?.term, last.hits[0]?.term],
        phases: [...phases],
        error,
        count,
      };
    }, code);

  const result = await install(null);
  // The dedicated worker and, where the machine has the cores, import workers for both archives.
  const cores = await page.evaluate(() => navigator.hardwareConcurrency);
  // Playwright does not report nested workers of WebKit.
  expect(started).toBe(browserName === "webkit" ? 1 : 1 + 2 * Math.min(2, cores - 1));
  expect(result.entries).toBe(4002);
  expect(result.terms).toEqual(["語2x0", "語5x999"]);
  expect(result.phases).toContain("Done");
  expect(result.error[1]).toContain("4");
  expect(result.count).toBe(1);

  for (const code of [
    "self.Worker = undefined;",
    "const W = Worker; self.Worker = function () { return new W('/missing.js', { type: 'module' }); };",
  ]) {
    expect(await install(code)).toEqual(result);
  }
});

test("cancelImport stops an import that waits for extra workers", async ({ page }) => {
  await openHarness(page);
  await definePageHelpers(page);
  const res = await page.evaluate(async (directory) => {
    const db = await window.Tachibana.open({ directory });
    const zip = window.makeYomitanZip("Large", null, window.largeBanks());
    let cancelled = null;
    let error = null;
    try {
      await db.install(zip, { onProgress: () => (cancelled ??= db.cancelImport()) });
    } catch (err) {
      error = err.code;
    }
    await cancelled;
    const after = (await db.list()).length;
    await db.install(zip);
    const count = (await db.list()).length;
    await db.close();
    return { error, after, count };
  }, `e2e-cancel-${Date.now()}`);
  expect(res.error).not.toBeNull();
  expect(res.after).toBe(0);
  expect(res.count).toBe(1);
});

test("a WebAssembly trap restarts the worker and keeps the installed dictionaries", async ({ page }) => {
  await openHarness(page);
  await definePageHelpers(page);
  const res = await page.evaluate(async (directory) => {
    // The announced size does not fit into the memory of the module, which traps while reserving it.
    const code = `self.fetch = (url, init) => String(url).endsWith("/huge.dic")
      ? Promise.resolve(new Response("x", { headers: { "content-length": "4000000000" } }))
      : nativeFetch(url, init);`;
    const db = await window.Tachibana.open({
      directory,
      workerUrl: window.workerWith(`const nativeFetch = self.fetch.bind(self);\n${code}`),
    });
    await db.install(window.makeYomitanZip("Kept"));
    const trap = db.installSudachi("https://example.invalid/huge.dic", { persist: false });
    const queued = db.list();
    const codes = [];
    for (const call of [trap, queued]) codes.push(await call.then(() => null, (err) => err.code));
    const titles = (await db.list()).map((dictionary) => dictionary.title);
    const loaded = await db.lookupWords({ text: "食べました", position: 0 });
    await db.close();
    return { codes, titles, term: loaded.words[0]?.term };
  }, `e2e-trap-${Date.now()}`);
  expect(res).toEqual({ codes: ["WorkerClosed", "WorkerClosed"], titles: ["Kept"], term: "食べる" });
});

test("an archive in a Blob is read in parts, and a failed read leaves the client usable", async ({ page }) => {
  await openHarness(page);
  await definePageHelpers(page);
  const res = await page.evaluate(async () => {
    const code = `
      Blob.prototype.arrayBuffer = () => Promise.reject(new Error("the archive was read whole"));
      const read = FileReaderSync.prototype.readAsArrayBuffer;
      FileReaderSync.prototype.readAsArrayBuffer = function (blob) {
        if (blob.type === "broken") throw new DOMException("the file changed", "NotReadableError");
        return read.call(this, blob);
      };
      const slice = Blob.prototype.slice;
      Blob.prototype.slice = function (start, end) { return slice.call(this, start, end, this.type); };`;
    const db = await window.Tachibana.open({ storage: "memory", workerUrl: window.workerWith(code) });
    const zip = window.makeYomitanZip("Large", null, window.largeBanks());
    const broken = await db.install(new Blob([zip], { type: "broken" })).then(
      () => null,
      (err) => [err.code, err.message.includes("the file changed")],
    );
    const installed = await db.install(new Blob([zip]));
    const last = await db.lookupExact({ query: "語5x999" });
    const count = (await db.list()).length;
    await db.close();

    const direct = await window.Tachibana.open({ storage: "memory" });
    const same = await direct.install(zip);
    await direct.close();
    return {
      broken,
      entries: Number(installed.entry_count),
      term: last.hits[0]?.term,
      count,
      sameHash: installed.source_sha256 === same.source_sha256,
    };
  });
  expect(res).toEqual({
    broken: ["InvalidArchive", true],
    entries: 4002,
    term: "語5x999",
    count: 1,
    sameHash: true,
  });
});
