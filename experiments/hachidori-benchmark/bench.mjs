#!/usr/bin/env node
// tachibana vs the engine of Hachidori, natively and in Chromium. See README.md.

import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { cpus, loadavg, release, totalmem } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { runBrowser } from "./browser.mjs";
import { median, render, schedule, summarize } from "./lib.mjs";

const HERE = import.meta.dirname;
const REPO = resolve(HERE, "../..");
const COLLECTION = resolve(REPO, "..");

const { values: args } = parseArgs({
  options: {
    out: { type: "string", default: join(HERE, "work", "runs", new Date().toISOString().replaceAll(":", "-")) },
    suite: { type: "string", default: "native,browser" },
    dictionary: { type: "string", multiple: true },
    frequency: { type: "string", default: join(COLLECTION, "jiten_freq_global.zip") },
    queries: { type: "string", multiple: true },
    hachidori: { type: "string", default: process.env.HACHIDORI_DIR ?? join(HERE, "work", "hachidori") },
    rounds: { type: "string", default: "7" },
    "browser-rounds": { type: "string", default: "5" },
    passes: { type: "string", default: "5" },
    seed: { type: "string", default: "20261223" },
    // A directory with an earlier build of tachibana (`hachidori_perf` and the `shipped` wasm), timed in the same rounds.
    baseline: { type: "string" },
  },
});

const HACHIDORI = resolve(args.hachidori);
const rounds = Number(args.rounds);
const browserRounds = Number(args["browser-rounds"]);
const passes = Number(args.passes);
const suites = args.suite.split(",");
const dictionaries = (args.dictionary ?? [
  join(COLLECTION, "jp-ru-kolobok-400k-v1.0.1-yomitan.zip"),
  join(COLLECTION, "nyars_yomitan_20261021.zip"),
]).map((path) => resolve(path));
const frequency = resolve(args.frequency);
const TACHIBANA = join(REPO, "target/release/examples/hachidori_perf");
const HOSHIDICTS = join(HERE, "work/native/hoshidicts-perf");
const BASELINE = args.baseline === undefined ? null : resolve(args.baseline);
const TACHIBANA_BEFORE = BASELINE === null ? null : join(BASELINE, "hachidori_perf");

const sh = (command, argv, cwd = REPO) => execFileSync(command, argv, { cwd, encoding: "utf8" }).trim();
const sha256 = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");
const size = (path) => (statSync(path).isDirectory()
  ? readdirSync(path).reduce((sum, name) => sum + size(join(path, name)), 0)
  : statSync(path).size);
/** Hachidori's content script sends its scan length of 16 code points from the tapped character on. */
// The C++ and Rust runners read one query per line, and a hover does not cross a line break either.
const window16 = (text) => [...text.split(/[\r\n]/u)[0]].slice(0, 16).join("");
/** A tap: the window hoshidicts gets, and the text with the UTF-8 position that tachibana gets. */
const tapAtStart = (window) => ({ window, text: window, position: 0 });

/** The whole line around a recorded tap. A reader hands tachibana the sentence, so it also searches left of the tap. */
function tapInLine(source, position) {
  const bytes = Buffer.from(source, "utf8");
  const before = bytes.subarray(0, position).toString("utf8").split(/[\r\n]/u).at(-1);
  const after = bytes.subarray(position).toString("utf8").split(/[\r\n]/u)[0];
  const text = before + after;
  if (text.includes("\t")) throw new Error(`a tab separates the fields of a query file: ${text}`);
  return { window: window16(after), text, position: Buffer.byteLength(before, "utf8") };
}

/**
 * Hachidori's own lookup corpus, plus the tapped positions of the collection's retrieval sets when present: once as the
 * bare window, once inside their lines. The two hold the same taps in the same order, so they differ only in the context.
 */
async function loadCorpora() {
  const corpora = {};
  const { hoverQueries } = await import(pathToFileURL(join(HACHIDORI, "benchmark/jmdict-lookup.mjs")).href);
  corpora["hachidori-hover"] = hoverQueries().map((query) => tapAtStart(window16(query.text)));
  const files = args.queries ?? ["v1", "v2", "pud", "human"].map((name) =>
    join(COLLECTION, `docs/datasets/context-retrieval-v3/${name}-kolobok.inputs.jsonl`)).filter(existsSync);
  const taps = files.flatMap((path) => readFileSync(path, "utf8").split("\n").filter(Boolean).map((line) => {
    const { source_text: text, position } = JSON.parse(line);
    return tapInLine(text, position);
  }));
  // A tap recorded at the very end of its text has no window.
  const seen = new Set();
  const distinct = taps.filter(({ window }) => window !== "" && !seen.has(window) && seen.add(window));
  if (distinct.length > 0) {
    corpora["retrieval-taps"] = distinct.map((tap) => tapAtStart(tap.window));
    corpora["retrieval-sentences"] = distinct;
  }
  return corpora;
}

/** /usr/bin/time reports the peak resident set of exactly one process: bytes on macOS, KiB on Linux. */
function measured(command, argv) {
  const darwin = process.platform === "darwin";
  const child = spawnSync("/usr/bin/time", [darwin ? "-l" : "-v", command, ...argv], { encoding: "utf8", maxBuffer: 1 << 29 });
  if (child.status !== 0) throw new Error(`${command} ${argv.join(" ")} failed:\n${child.stderr}`);
  const peak = darwin
    ? Number(/(\d+)\s+maximum resident set size/u.exec(child.stderr)[1])
    : Number(/Maximum resident set size \(kbytes\): (\d+)/u.exec(child.stderr)[1]) * 1024;
  return { ...JSON.parse(child.stdout), peak_rss_bytes: peak };
}

/** Alternates which engine of a round goes first, so neither always runs on the colder or hotter machine. */
const ordered = (names, round) => (round % 2 === 0 ? names : [...names].reverse());

function runImports(out) {
  const rows = [];
  const installs = {};
  for (const archive of [...dictionaries, frequency]) {
    const samples = { tachibana: [], ...(BASELINE === null ? {} : { "tachibana before": [] }), hoshidicts: [] };
    const binaries = { tachibana: TACHIBANA, "tachibana before": TACHIBANA_BEFORE, hoshidicts: HOSHIDICTS };
    const key = archive.split("/").pop().replace(/\.zip$/u, "");
    for (let round = 0; round < rounds; round += 1) {
      for (const engine of ordered(Object.keys(samples), round)) {
        const dir = join(out, "installs", engine, key);
        rmSync(dir, { recursive: true, force: true });
        mkdirSync(dir, { recursive: true });
        const report = measured(binaries[engine], ["import", dir, archive]);
        samples[engine].push(report.import_ms);
        const installed = engine === "hoshidicts" ? join(dir, readdirSync(dir)[0]) : dir;
        installs[key] = { ...installs[key], [engine]: installed, title: report.title ?? installs[key]?.title };
      }
    }
    // tachibana ranks by a frequency dictionary of the installation, so that scenario reads a second store that holds
    // both. Without one, its words would carry frequency rows that hoshidicts does not read.
    if (archive !== frequency) {
      installs[key].withFrequency = {};
      for (const engine of Object.keys(samples).filter((name) => name !== "hoshidicts")) {
        const store = join(out, "installs", `${engine} with frequency`, key);
        mkdirSync(store, { recursive: true });
        for (const zip of [archive, frequency]) measured(binaries[engine], ["import", store, zip]);
        installs[key].withFrequency[engine] = store;
      }
    }
    for (const [engine, values] of Object.entries(samples)) {
      rows.push({ dictionary: key, engine, ms: median(values), min: Math.min(...values), max: Math.max(...values),
        bytes: size(installs[key][engine]) });
    }
    console.error(`imported ${key}`);
  }
  return { rows, installs };
}

function runNative(out, corpora) {
  const { rows, installs } = runImports(out);
  const scenarios = [];
  const jiten = installs[frequency.split("/").pop().replace(/\.zip$/u, "")];
  for (const [corpus, queries] of Object.entries(corpora)) {
    const windowFile = join(out, `${corpus}.windows.txt`);
    const tapFile = join(out, `${corpus}.taps.txt`);
    const scheduleFile = join(out, `${corpus}.schedule.txt`);
    writeFileSync(windowFile, `${queries.map((tap) => tap.window).join("\n")}\n`);
    writeFileSync(tapFile, `${queries.map((tap) => `${tap.position}\t${tap.text}`).join("\n")}\n`);
    writeFileSync(scheduleFile, `${schedule(queries.length, passes + 1, Number(args.seed)).map((order) => order.join(" ")).join("\n")}\n`);
    for (const archive of dictionaries) {
      const key = archive.split("/").pop().replace(/\.zip$/u, "");
      for (const useFrequency of [false, true]) {
        for (const operation of ["load", "resolve"]) {
          const hoshidicts = (limit) => () => measured(HOSHIDICTS, ["run", installs[key].hoshidicts,
            useFrequency ? jiten.hoshidicts : "-", useFrequency ? jiten.title : "-", windowFile, scheduleFile,
            operation === "load" ? "text" : "no-text", String(limit), "16"]);
          // Each build reads the installation it imported: an earlier one may not know the current snapshot format.
          const tachibana = (engine, binary) => () => measured(binary, ["run",
            useFrequency ? installs[key].withFrequency[engine] : installs[key][engine],
            useFrequency ? "installed" : "-", tapFile, scheduleFile, operation]);
          const engines = {
            // The limit Hachidori ships, and the one tachibana's reader profile ships.
            "hoshidicts (limit 32)": hoshidicts(32),
            "hoshidicts (limit 16)": hoshidicts(16),
            "tachibana (reader, limit 16)": tachibana("tachibana", TACHIBANA),
          };
          if (BASELINE !== null) engines["tachibana before"] = tachibana("tachibana before", TACHIBANA_BEFORE);
          const runs = Object.fromEntries(Object.keys(engines).map((name) => [name, []]));
          for (let round = 0; round < rounds; round += 1) {
            for (const name of ordered(Object.keys(engines), round)) runs[name].push(engines[name]());
          }
          const title = `Native · ${operation === "load" ? "lookup with article bodies" : "lookup without article bodies"}`
            + ` · ${key} · ${useFrequency ? "Jiten frequency" : "no frequency"} · ${corpus}`;
          scenarios.push({ title, queries: queries.length, rounds, passes, runs,
            summary: summarize(queries, runs, "hoshidicts (limit 32)") });
          console.error(title);
        }
      }
    }
  }
  return { scenarios, imports: { title: "Native import", rows } };
}

function environment() {
  const optional = (command, argv) => {
    try { return sh(command, argv); } catch { return null; }
  };
  return {
    recorded_at: new Date().toISOString(),
    cpu: cpus()[0].model,
    logical_cpus: cpus().length,
    memory_gib: totalmem() / 2 ** 30,
    os: `${process.platform} ${release()}`,
    power: optional("pmset", ["-g", "batt"])?.split("\n")[0] ?? null,
    thermal: optional("pmset", ["-g", "therm"]),
    low_power_mode: optional("pmset", ["-g"])?.match(/lowpowermode\s+(\d)/u)?.[1] ?? null,
    load_average_before: loadavg(),
    node: process.version,
    rustc: sh("rustc", ["--version"]),
    cxx: sh("c++", ["--version"]).split("\n")[0],
    tachibana: `${sh("git", ["rev-parse", "HEAD"])}${sh("git", ["status", "--porcelain", "--untracked-files=no"]) ? " (dirty)" : ""}`,
    hachidori: sh("git", ["rev-parse", "HEAD"], HACHIDORI),
    hoshidicts: sh("git", ["rev-parse", "HEAD"], join(HACHIDORI, "third_party/hoshidicts")),
    inputs: Object.fromEntries([...dictionaries, frequency].map((path) => [path.split("/").pop(), sha256(path)])),
  };
}

const out = resolve(args.out);
if (existsSync(join(out, "report.json"))) throw new Error(`${out} already holds a report`);
mkdirSync(out, { recursive: true });
const report = { environment: environment(), scenarios: [], imports: [] };
const corpora = await loadCorpora();
if (suites.includes("native")) {
  const native = runNative(out, corpora);
  report.scenarios.push(...native.scenarios);
  report.imports.push(native.imports);
}
if (suites.includes("browser")) {
  const browser = await runBrowser({ repo: REPO, hachidori: HACHIDORI, dictionaries, frequency, corpora,
    rounds: browserRounds, passes, seed: Number(args.seed), report, baseline: BASELINE });
  report.scenarios.push(...browser.scenarios);
  report.imports.push(browser.imports);
}
report.environment.load_average_after = loadavg();
rmSync(join(out, "installs"), { recursive: true, force: true });
writeFileSync(join(out, "report.json"), JSON.stringify(report));
writeFileSync(join(out, "report.md"), render(report));
console.log(join(out, "report.md"));
