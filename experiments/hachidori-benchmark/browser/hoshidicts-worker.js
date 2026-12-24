// Hachidori's Chrome runtime: the threaded WasmFS build on OPFS, called with the extension's own defaults
// (32 results, scan length 16, frequency order as the options send it).

import createHoshidicts from "/hachidori/hoshidicts-threaded.mjs";
import { fetchBytes, measure, serveJob } from "./measure.js";

serveJob(async (job) => {
  const started = performance.now();
  const M = await createHoshidicts();
  const call = (name, type, types, args) => M.ccall(name, type, types, args);
  const fail = (what) => new Error(`${what}: ${call("hdw_last_error", "string", [], [])}`);
  if (call("hdw_init_storage", "number", ["number"], [1]) !== 1) throw fail("hdw_init_storage");

  if (job.phase === "import") {
    const import_ms = [];
    const titles = [];
    M.FS.mkdir("/work");
    for (const url of job.archives) {
      const bytes = await fetchBytes(url);
      const begin = performance.now();
      M.FS.writeFile("/work/archive.zip", bytes);
      const report = JSON.parse(call("hdw_import", "string", ["string", "string", "number"], ["/work/archive.zip", "/dicts", 0]));
      if (!report.success) throw new Error(report.error);
      import_ms.push(performance.now() - begin);
      M.FS.unlink("/work/archive.zip");
      titles.push(report.title);
    }
    return { import_ms, titles };
  }

  const { titles } = job;
  for (const [i, title] of titles.entries()) {
    // Kind 0 is a term dictionary, 1 a frequency dictionary.
    if (call("hdw_add_dict", "number", ["string", "number", "number", "number"], [`/dicts/${title}`, i === 0 ? 0 : 1, 0, 0]) !== 1) {
      throw fail("hdw_add_dict");
    }
  }

  const options = JSON.stringify({
    frequencyDictionary: titles[1] ?? "",
    frequencyOrder: titles[1] ? "ascending" : "auto",
    primaryReading: "",
    metadataOnlyTerms: false,
  });
  const lookup = ({ window }) =>
    JSON.parse(call("hdw_lookup", "string", ["string", "number", "number", "string"], [window, 32, 16, options]));
  const describe = ({ results }) => {
    const top = results[0];
    return {
      term: top?.term.expression ?? null,
      reading: top ? top.term.reading || top.term.expression : null,
      matched: top ? [...top.matched].length : 0,
      words: new Set(results.map(({ term }) => `${term.expression}\0${term.reading}`)).size,
      articles: results.reduce((sum, { term }) => sum + term.glossaries.length, 0),
    };
  };
  const measured = await measure(job, lookup, describe, started);
  return { ...measured, wasm_memory_bytes: M.HEAPU8.buffer.byteLength };
});
