// The @ilyankin/tachibana runtime without its multi-tab messaging: the engine on the OPFS sahpool VFS, called through
// lookup_words, which resolves a tap and loads every selected word.

import { fetchBytes, measure, serveJob } from "./measure.js";

serveJob(async (job) => {
  const started = performance.now();
  const { default: init, WasmEngine } = await import(`${job.module}tachibana_wasm.js`);
  const wasm = await init();
  const engine = await WasmEngine.open_opfs("bench", undefined);

  if (job.phase === "import") {
    const import_ms = [];
    for (const url of job.archives) {
      const bytes = await fetchBytes(url);
      const begin = performance.now();
      await engine.ensure_import_capacity();
      engine.install(bytes, undefined, undefined);
      import_ms.push(performance.now() - begin);
    }
    return { import_ms };
  }
  if (job.archives.length > 1) engine.configure({ frequency: { type: "Installed" } });

  let request = 0n;
  const lookup = ({ text, position }) => engine.lookup_words({
    schema_version: 2, request_id: ++request, text, position, unit: "Utf8Bytes",
  });
  const describe = ({ decision, words }, { text }) => {
    const top = words[0];
    const span = decision.highlight;
    return {
      term: top?.term ?? null,
      reading: top?.reading ?? null,
      matched: span ? [...text.slice(span.utf16.start, span.utf16.end)].length : 0,
      words: words.length,
      articles: words.reduce((sum, word) => sum + word.sections.reduce((n, section) => n + section.articles.length, 0), 0),
    };
  };
  const measured = await measure(job, lookup, describe, started);
  return { ...measured, wasm_memory_bytes: wasm.memory.buffer.byteLength };
});
