// The timed part, the same for both engines: `lookup` returns the reply as a JavaScript object, as each engine's host
// receives it. Messaging, rendering and each project's host post-processing are outside the clock.

export async function measure(job, lookup, describe, started) {
  const { queries, schedule } = job;
  const timed = (tap) => {
    const started = performance.now();
    const reply = lookup(tap);
    const elapsed = (performance.now() - started) * 1000;
    globalThis.sink = reply;
    return elapsed;
  };
  timed(queries[0]);
  // From the start of the runtime to the first reply: what a restarted host waits for.
  const ready_ms = performance.now() - started;
  const samples_us = [];
  const pass_wall_ms = [];
  // The first pass is the warm-up: it fills caches and lets V8 tier the hot functions up to TurboFan.
  for (const [pass, order] of schedule.entries()) {
    const row = new Array(queries.length).fill(0);
    const passStarted = performance.now();
    for (const index of order) row[index] = timed(queries[index]);
    if (pass > 0) {
      pass_wall_ms.push(performance.now() - passStarted);
      samples_us.push(row);
    }
  }
  return { ready_ms, samples_us, pass_wall_ms, answers: queries.map((tap) => describe(lookup(tap), tap)) };
}

export function serveJob(run) {
  self.onmessage = async ({ data }) => {
    try {
      self.postMessage({ result: await run(data) });
    } catch (error) {
      self.postMessage({ error: String(error?.stack ?? error?.message ?? JSON.stringify(error)) });
    }
  };
}

export const fetchBytes = async (url) => new Uint8Array(await (await fetch(url)).arrayBuffer());
