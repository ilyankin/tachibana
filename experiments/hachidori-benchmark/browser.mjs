// The browser suite: each engine's shipped WebAssembly build in a dedicated module worker of Chromium, on OPFS, on a
// cross-origin isolated page. Cross-origin isolation gives performance.now() 5 µs resolution instead of 100 µs, and
// Hachidori's threaded runtime needs it for SharedArrayBuffer.

import { createReadStream, existsSync, mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join, resolve, sep } from "node:path";
import { pathToFileURL } from "node:url";

import { median, schedule, summarize } from "./lib.mjs";

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".wasm": "application/wasm" };

async function serve(routes) {
  const server = createServer((request, response) => {
    const path = decodeURIComponent(new URL(request.url, "http://localhost").pathname);
    const [, mount, ...rest] = path.split("/");
    let file = null;
    if (mount === "") file = join(import.meta.dirname, "page.html");
    else if (mount === "data") file = routes.data[rest.join("/")] ?? null;
    else if (routes[mount]) {
      const candidate = resolve(routes[mount], ...rest);
      if (candidate.startsWith(routes[mount] + sep)) file = candidate;
    }
    if (file === null || !existsSync(file)) {
      response.writeHead(404).end();
      return;
    }
    response.writeHead(200, {
      "content-type": TYPES[extname(file)] ?? "application/octet-stream",
      "cross-origin-opener-policy": "same-origin",
      "cross-origin-embedder-policy": "require-corp",
      "cache-control": "no-store",
    });
    createReadStream(file).pipe(response);
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  return server;
}

export async function runBrowser({ repo, hachidori, dictionaries, frequency, corpora, rounds, passes, seed, report, baseline = null }) {
  const playwright = pathToFileURL(join(repo, "packages/tachibana/node_modules/playwright-core/index.mjs")).href;
  const { chromium } = await import(playwright);
  const speed = join(import.meta.dirname, "work/wasm-speed");
  const builds = { "tachibana (shipped wasm)": join(repo, "packages/tachibana/wasm") };
  if (existsSync(speed)) builds["tachibana (wasm -O3 + simd)"] = speed;
  const before = baseline === null ? null : join(baseline, "shipped");
  if (before !== null) builds["tachibana before (shipped wasm)"] = before;
  const archives = [...dictionaries, frequency];
  const server = await serve({
    browser: join(import.meta.dirname, "browser"),
    hachidori: join(hachidori, "extension/vendor"),
    shipped: builds["tachibana (shipped wasm)"],
    speed,
    ...(before === null ? {} : { before }),
    data: Object.fromEntries(archives.map((path, i) => [String(i), path])),
  });
  const origin = `http://127.0.0.1:${server.address().port}`;

  /** One engine in a fresh browser profile: empty OPFS, empty code cache. */
  async function session(engine, job) {
    const profile = mkdtempSync(join(tmpdir(), "hachidori-bench-"));
    // The full Chromium in new headless mode; Playwright's default headless shell is a different binary.
    const context = await chromium.launchPersistentContext(profile, { channel: "chromium", headless: true });
    try {
      report.environment.chromium = context.browser()?.version() ?? report.environment.chromium;
      const page = await context.newPage();
      page.on("console", (message) => console.error(`[page] ${message.text()}`));
      await page.goto(origin);
      const worker = engine === "hoshidicts" ? "/browser/hoshidicts-worker.js" : "/browser/tachibana-worker.js";
      const run = (phase) => page.evaluate(({ worker, job }) => globalThis.runInWorker(worker, job), { worker, job: phase });
      // Two workers: the lookup one opens what the import one left on OPFS, so its memory holds no import high-water
      // mark. Hachidori imports in a worker of its own for the same reason.
      const imported = await run({ ...job, phase: "import" });
      return { ...imported, ...(await run({ ...job, ...imported, phase: "lookup" })) };
    } finally {
      await context.close();
      rmSync(profile, { recursive: true, force: true });
    }
  }

  const scenarios = [];
  const importSamples = new Map();
  try {
    const engines = {
      hoshidicts: { engine: "hoshidicts" },
      ...Object.fromEntries(Object.entries(builds).map(([name, dir]) =>
        [name, { engine: "tachibana", module: dir === speed ? "/speed/" : dir === before ? "/before/" : "/shipped/" }])),
    };
    for (const [corpus, queries] of Object.entries(corpora)) {
      for (const [index, archive] of dictionaries.entries()) {
        const key = archive.split("/").pop().replace(/\.zip$/u, "");
        for (const useFrequency of [false, true]) {
          const runs = Object.fromEntries(Object.keys(engines).map((name) => [name, []]));
          for (let round = 0; round < rounds; round += 1) {
            const names = Object.keys(engines);
            for (const name of round % 2 === 0 ? names : [...names].reverse()) {
              const { engine, module } = engines[name];
              const result = await session(engine, {
                module,
                archives: [`/data/${index}`, ...(useFrequency ? [`/data/${dictionaries.length}`] : [])],
                queries,
                schedule: schedule(queries.length, passes + 1, seed),
              });
              for (const [i, ms] of result.import_ms.entries()) {
                const dictionary = i === 0 ? key : frequency.split("/").pop().replace(/\.zip$/u, "");
                const id = JSON.stringify([dictionary, name]);
                importSamples.set(id, [...(importSamples.get(id) ?? []), ms]);
              }
              runs[name].push(result);
            }
          }
          const title = `Chromium · lookup with article bodies · ${key} · ${useFrequency ? "Jiten frequency" : "no frequency"} · ${corpus}`;
          scenarios.push({ title, queries: queries.length, rounds, passes, runs, summary: summarize(queries, runs, "hoshidicts") });
          console.error(title);
        }
      }
    }
  } finally {
    server.close();
  }
  const rows = [...importSamples].map(([id, values]) => {
    const [dictionary, engine] = JSON.parse(id);
    return { dictionary, engine, ms: median(values), min: Math.min(...values), max: Math.max(...values) };
  }).sort((a, b) => a.dictionary.localeCompare(b.dictionary) || a.engine.localeCompare(b.engine));
  return { scenarios, imports: { title: "Chromium import into OPFS", rows } };
}
