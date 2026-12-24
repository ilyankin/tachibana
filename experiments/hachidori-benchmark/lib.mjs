// Statistics and the report, shared by the native and browser suites.

export const median = (values) => quantile([...values].sort((a, b) => a - b), 0.5);

export function quantile(sorted, q) {
  if (sorted.length === 0) return NaN;
  const at = (sorted.length - 1) * q;
  const low = Math.floor(at);
  return sorted[low] + (sorted[Math.ceil(at)] - sorted[low]) * (at - low);
}

const geomean = (values) => Math.exp(values.reduce((sum, value) => sum + Math.log(value), 0) / values.length);

/** Deterministic shuffle: both engines replay the same order, and a later run repeats it. */
export function schedule(count, passes, seed) {
  let state = seed >>> 0;
  const random = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t ^= t + Math.imul(t ^ (t >>> 7), 61 | t);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  return Array.from({ length: passes }, () => {
    const order = Array.from({ length: count }, (_, index) => index);
    for (let i = count - 1; i > 0; i -= 1) {
      const j = Math.floor(random() * (i + 1));
      [order[i], order[j]] = [order[j], order[i]];
    }
    return order;
  });
}

const perQuery = (runs, indexes) => indexes.map((i) => median(runs.flatMap((run) => run.samples_us.map((pass) => pass[i]))));

function distribution(runs, indexes) {
  const values = perQuery(runs, indexes).sort((a, b) => a - b);
  return {
    p50: quantile(values, 0.5),
    p95: quantile(values, 0.95),
    p99: quantile(values, 0.99),
    mean: values.reduce((sum, value) => sum + value, 0) / values.length,
  };
}

/**
 * Candidate over baseline, per query, one geometric mean per round (the two runs of a round share the machine state of
 * that moment). Returns the median round and the range over rounds.
 */
function ratio(candidate, baseline, indexes) {
  const rounds = candidate.map((run, round) => {
    const ours = perQuery([run], indexes);
    const theirs = perQuery([baseline[round]], indexes);
    return geomean(ours.map((value, i) => Math.max(value, 1e-3) / Math.max(theirs[i], 1e-3)));
  });
  return { median: median(rounds), min: Math.min(...rounds), max: Math.max(...rounds) };
}

/** Same top word over the same span of the text: the subset on which both engines did comparable work. */
// A dictionary may write a reading in katakana and an engine report it in hiragana; that is one reading.
const kana = (text) => text?.replace(/[ァ-ヶ]/gu, (c) => String.fromCodePoint(c.codePointAt(0) - 0x60));
const agrees = (a, b) => a.term !== null && a.term === b.term && kana(a.reading) === kana(b.reading) && a.matched === b.matched;

export function summarize(queries, runs, baselineName) {
  const all = queries.map((_, i) => i);
  const baseline = runs[baselineName];
  const summary = {};
  for (const [name, rounds] of Object.entries(runs)) {
    const answers = rounds[0].answers;
    const same = all.filter((i) => agrees(answers[i], baseline[0].answers[i]));
    const mean = (key) => answers.reduce((sum, answer) => sum + answer[key], 0) / answers.length;
    summary[name] = {
      lookup_us: distribution(rounds, all),
      agreement_lookup_us: distribution(rounds, same),
      throughput_per_s: median(rounds.flatMap((run) => run.pass_wall_ms.map((ms) => (queries.length / ms) * 1000))),
      ratio_to_baseline: name === baselineName ? null : ratio(rounds, baseline, all),
      agreement_ratio_to_baseline: name === baselineName ? null : ratio(rounds, baseline, same),
      found: answers.filter((answer) => answer.term !== null).length,
      same_top_as_baseline: same.length,
      longer_match_than_baseline: all.filter((i) => answers[i].matched > baseline[0].answers[i].matched).length,
      shorter_match_than_baseline: all.filter((i) => answers[i].matched < baseline[0].answers[i].matched).length,
      mean_words: mean("words"),
      mean_articles: mean("articles"),
    };
    for (const key of ["ready_ms", "peak_rss_bytes", "wasm_memory_bytes"]) {
      if (rounds[0][key] !== undefined) summary[name][key] = median(rounds.map((run) => run[key]));
    }
  }
  return summary;
}

const fixed = (value, digits = 1) => value.toFixed(digits);
const times = (r) => (r === null ? "1" : `${fixed(r.median, 2)} (${fixed(r.min, 2)}–${fixed(r.max, 2)})`);
const table = (head, rows) =>
  [`| ${head.join(" | ")} |`, `|${head.map((_, i) => (i === 0 ? "---" : "---:")).join("|")}|`, ...rows.map((r) => `| ${r.join(" | ")} |`)].join("\n");

export function render(report) {
  const out = [`# tachibana vs Hachidori (hoshidicts)`, "", "```json", JSON.stringify(report.environment, null, 2), "```"];
  for (const scenario of report.scenarios) {
    const names = Object.keys(scenario.summary);
    const row = (name) => scenario.summary[name];
    out.push("", `## ${scenario.title}`, "", `${scenario.queries} queries, ${scenario.rounds} rounds, ${scenario.passes} measured passes.`, "");
    out.push(table(
      ["Engine", "p50, µs", "p95, µs", "p99, µs", "mean, µs", "lookups/s", "time ratio (range)", "ratio, same top word"],
      names.map((name) => {
        const s = row(name);
        return [name, fixed(s.lookup_us.p50), fixed(s.lookup_us.p95), fixed(s.lookup_us.p99), fixed(s.lookup_us.mean),
          fixed(s.throughput_per_s, 0), times(s.ratio_to_baseline), times(s.agreement_ratio_to_baseline)];
      }),
    ), "");
    const memory = row(names[0]).peak_rss_bytes !== undefined ? "peak_rss_bytes" : "wasm_memory_bytes";
    out.push(table(
      ["Engine", "found", "same top word", "longer match", "shorter match", "words/query", "articles/query", "open + first lookup, ms",
        memory === "peak_rss_bytes" ? "peak RSS, MiB" : "wasm memory, MiB"],
      names.map((name) => {
        const s = row(name);
        return [name, s.found, s.same_top_as_baseline, s.longer_match_than_baseline, s.shorter_match_than_baseline,
          fixed(s.mean_words, 2), fixed(s.mean_articles, 2), fixed(s.ready_ms, 1), fixed(s[memory] / 1048576)];
      }),
    ));
  }
  for (const imports of report.imports) {
    out.push("", `## ${imports.title}`, "", table(
      ["Dictionary", "Engine", "import, ms (min–max)", "installed size, MiB"],
      imports.rows.map((r) => [r.dictionary, r.engine, `${fixed(r.ms, 0)} (${fixed(r.min, 0)}–${fixed(r.max, 0)})`,
        r.bytes === undefined ? "—" : fixed(r.bytes / 1048576)]),
    ));
  }
  return `${out.join("\n")}\n`;
}
