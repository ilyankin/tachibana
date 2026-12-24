import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

import { expect, test as base } from "@playwright/test";

async function clearStorage(context) {
  const used = context.pages();
  const page = await context.newPage();
  for (const other of used) await other.close();
  await page.goto("/package.json");
  await page.evaluate(async () => {
    const root = await navigator.storage.getDirectory();
    const names = [];
    for await (const name of root.keys()) names.push(name);
    for (const name of names) await root.removeEntry(name, { recursive: true }).catch(() => {});
  });
}

/** WebKit has no OPFS in the in-memory contexts of Playwright, so its tests run in a profile on disk. */
export const test = base.extend({
  context: async ({ context, playwright, browserName, baseURL }, use) => {
    if (browserName !== "webkit") {
      await use(context);
      return;
    }
    const profile = mkdtempSync(path.join(tmpdir(), "tachibana-webkit-"));
    const persistent = await playwright.webkit.launchPersistentContext(profile, { baseURL });
    try {
      await use(persistent);
      // On macOS the profiles share one OPFS, which outlives them. On Linux it is part of the profile.
      if (process.platform === "darwin") await clearStorage(persistent);
    } finally {
      await persistent.close();
      rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
    }
  },
});

export { expect };
