import { execFileSync, spawn } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test } from "./fixtures.mjs";

const pkgRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const viteBin = path.join(pkgRoot, "node_modules/.bin/vite");
const viteConfig = path.join(pkgRoot, "tests/vite-smoke/vite.config.mjs");

async function waitForUrl(url, timeoutMs = 15_000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try {
      const res = await fetch(url);
      if (res.ok) return;
    } catch {
      // Wait for preview server to bind.
    }
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error(`Timed out waiting for ${url}`);
}

test("Vite production bundle loads Worker and WASM cleanly", async ({ page, browserName }) => {
  execFileSync(viteBin, ["build", "--config", viteConfig], {
    cwd: pkgRoot,
    stdio: "pipe",
  });

  const previewPort = 4179;
  const preview = spawn(
    viteBin,
    ["preview", "--config", viteConfig, "--host", "127.0.0.1", "--port", String(previewPort), "--strictPort"],
    { cwd: pkgRoot, stdio: "pipe" },
  );

  try {
    const url = `http://127.0.0.1:${previewPort}/`;
    await waitForUrl(url);
    let workers = 0;
    page.on("worker", () => workers++);
    await page.goto(url);
    await page.waitForFunction(
      () => {
        const text = document.getElementById("out")?.textContent ?? "";
        return text.startsWith("OK:") || text.startsWith("ERR:");
      },
      undefined,
      { timeout: 20_000 },
    );
    const text = await page.locator("#out").textContent();
    expect(text).toBe("OK:食べる");
    // The bundled worker starts import workers from its own URL.
    const cores = await page.evaluate(() => navigator.hardwareConcurrency);
    // Playwright does not report nested workers of WebKit.
    expect(workers).toBe(browserName === "webkit" ? 1 : 1 + Math.min(2, cores - 1));
  } finally {
    preview.kill("SIGTERM");
  }
});
