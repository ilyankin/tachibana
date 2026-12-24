import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { Coordinator, prepareFollowerArgs } from "../../dist/coordinator.js";
import { TachibanaError, isSerializedError } from "../../dist/error.js";
import {
  HANDLE_DEPENDENT_METHODS,
  HOST_CONTRACT_SCHEMA_VERSION,
  IDEMPOTENT_READ_METHODS,
  MUTATION_CHANGE_REASON,
  RPC_PROTOCOL_VERSION,
} from "../../dist/protocol.js";

const here = path.dirname(fileURLToPath(import.meta.url));
const contractV2Fixture = JSON.parse(
  readFileSync(path.resolve(here, "../../../../tests/fixtures/contract-v2.json"), "utf8"),
);

/** Deterministic in-memory BroadcastChannel hub for multi-tab Coordinator tests. */
class MockBroadcastBus {
  constructor() {
    this.channels = new Map();
  }

  createChannel(name) {
    let group = this.channels.get(name);
    if (!group) {
      group = new Set();
      this.channels.set(name, group);
    }
    const channel = {
      name,
      onmessage: null,
      closed: false,
      postMessage(data) {
        if (this.closed) return;
        for (const peer of [...group]) {
          if (peer === channel || peer.closed) continue;
          queueMicrotask(() => {
            if (!peer.closed) {
              peer.onmessage?.({ data });
            }
          });
        }
      },
      close() {
        this.closed = true;
        group.delete(channel);
      },
    };
    group.add(channel);
    return channel;
  }
}

/** Deterministic in-memory Web Locks implementation supporting `ifAvailable` and `signal`. */
class MockLockManager {
  constructor() {
    this.held = new Map();
    this.queues = new Map();
    this.requestedNames = [];
  }

  request(name, options, callback) {
    this.requestedNames.push(name);
    const run = async () => {
      this.held.set(name, true);
      try {
        await callback({ name });
      } finally {
        this.held.delete(name);
        const queue = this.queues.get(name);
        if (queue && queue.length > 0) {
          const next = queue.shift();
          next();
        }
      }
    };

    if (!this.held.get(name)) {
      return run();
    }
    if (options?.ifAvailable) {
      return Promise.resolve(callback(null));
    }

    return new Promise((resolve, reject) => {
      let queue = this.queues.get(name);
      if (!queue) {
        queue = [];
        this.queues.set(name, queue);
      }
      const onAbort = () => {
        const idx = queue.indexOf(grant);
        if (idx >= 0) queue.splice(idx, 1);
        reject(new DOMException("Lock request aborted", "AbortError"));
      };
      const grant = () => {
        options?.signal?.removeEventListener("abort", onAbort);
        run().then(resolve, reject);
      };
      if (options?.signal?.aborted) {
        onAbort();
        return;
      }
      options?.signal?.addEventListener("abort", onAbort, { once: true });
      queue.push(grant);
    });
  }
}

/** Mock Worker simulating v2 HostSession generations, handle validation, and session invalidation. */
function createMockWorkerFactory(opts = {}) {
  let workerIndex = 0;
  const workers = [];
  const factory = () => {
    workerIndex += 1;
    const workerGen = opts.workerGeneration?.(workerIndex) ?? `worker-gen-${workerIndex}`;
    const schemaVersion = opts.contractSchemaVersion ?? HOST_CONTRACT_SCHEMA_VERSION;
    let sessionGen = `session-${workerIndex}-1`;
    let sessionSeq = 1;
    let nextHandleSeq = 0n;
    const liveHandles = new Map();
    const calls = [];
    let terminated = false;

    const worker = {
      workerGen,
      calls,
      onmessage: null,
      onerror: null,
      terminate() {
        terminated = true;
      },
      postMessage(msg) {
        if (terminated) return;
        const reply = (payload) => {
          queueMicrotask(() => {
            if (!terminated) {
              worker.onmessage?.({ data: payload });
            }
          });
        };
        if (msg.kind === "init") {
          reply({
            kind: "res",
            id: msg.id,
            ok: true,
            value: { workerGeneration: workerGen, contractSchemaVersion: schemaVersion },
          });
          return;
        }
        calls.push({ method: msg.method, args: msg.args });
        if (opts.onRpc?.({ worker, msg, reply })) {
          return;
        }
        try {
          let value;
          switch (msg.method) {
            case "pauseStorage":
              value = undefined;
              break;
            case "resolve": {
              const req = msg.args[0];
              nextHandleSeq += 1n;
              const resolution_id = { generation: sessionGen, sequence: nextHandleSeq };
              liveHandles.set(nextHandleSeq, { req, released: false });
              value = {
                schema_version: HOST_CONTRACT_SCHEMA_VERSION,
                request_id: req.request_id,
                resolution_id,
                decision: {
                  resolved_position: { utf8: 4, utf16: req.position },
                  highlight: { utf8: { start: 4, end: 7 }, utf16: { start: 2, end: 3 } },
                  token: null,
                  context_status: "Unavailable",
                  outcome: "Found",
                  limits_reached: [],
                },
                words: [
                  {
                    id: { resolution_id, index: 0 },
                    term: "生",
                    reading: "せい",
                    span: { utf8: { start: 4, end: 7 }, utf16: { start: 2, end: 3 } },
                    hits: [],
                    origins: ["Direct"],
                  },
                ],
              };
              break;
            }
            case "loadSelected": {
              const req = msg.args[0];
              if (req.resolution_id.generation !== sessionGen) {
                throw new TachibanaError("ForeignResolution", "session replaced", {
                  requestId: req.request_id,
                });
              }
              const entry = liveHandles.get(req.resolution_id.sequence);
              if (!entry || entry.released) {
                throw new TachibanaError("StaleResolution", "resolution released", {
                  requestId: req.request_id,
                });
              }
              value = {
                schema_version: HOST_CONTRACT_SCHEMA_VERSION,
                request_id: req.request_id,
                resolution_id: req.resolution_id,
                decision: {
                  resolved_position: { utf8: 4, utf16: 2 },
                  highlight: { utf8: { start: 4, end: 7 }, utf16: { start: 2, end: 3 } },
                  token: null,
                  context_status: "Unavailable",
                  outcome: "Found",
                  limits_reached: [],
                },
                words: [],
              };
              break;
            }
            case "releaseResolution": {
              const id = msg.args[0];
              if (id.generation !== sessionGen) {
                throw new TachibanaError("ForeignResolution", "session replaced");
              }
              const entry = liveHandles.get(id.sequence);
              if (!entry) {
                throw new TachibanaError("StaleResolution", "unknown sequence");
              }
              entry.released = true;
              value = undefined;
              break;
            }
            case "lookupWords": {
              const req = msg.args[0];
              value = {
                schema_version: HOST_CONTRACT_SCHEMA_VERSION,
                request_id: req.request_id,
                decision: {
                  resolved_position: { utf8: 4, utf16: req.position },
                  highlight: { utf8: { start: 4, end: 7 }, utf16: { start: 2, end: 3 } },
                  token: null,
                  context_status: "Unavailable",
                  outcome: "Found",
                  limits_reached: [],
                },
                words: [],
              };
              break;
            }
            case "setEnabled":
            case "configure":
            case "install":
            case "delete": {
              sessionSeq += 1;
              sessionGen = `session-${workerIndex}-${sessionSeq}`;
              liveHandles.clear();
              value = undefined;
              break;
            }
            default:
              value = [];
          }
          reply({ kind: "res", id: msg.id, ok: true, value });
        } catch (err) {
          reply({
            kind: "res",
            id: msg.id,
            ok: false,
            error: TachibanaError.fromUnknown(err).toPayload(),
          });
        }
      },
    };
    workers.push(worker);
    return worker;
  };
  return { createWorker: factory, workers };
}

test("TachibanaError round-trips ContractError with bigint request_id and InstallConflict", () => {
  const conflict = {
    dictionary_id: "dict-1",
    title: "JMdict",
    revision: "2026-01-01",
    archive_title: "JMdict",
    archive_revision: "2026-02-01",
  };
  const err = TachibanaError.fromUnknown({
    code: "AlreadyInstalled",
    message: "JMdict is already installed",
    request_id: 18446744073709551615n,
    conflict,
  });

  assert.equal(err.name, "TachibanaError");
  assert.equal(err.code, "AlreadyInstalled");
  assert.equal(err.requestId, 18446744073709551615n);
  assert.deepEqual(err.conflict, conflict);

  const payload = err.toPayload();
  assert.equal(isSerializedError(payload), true);
  assert.equal(payload.request_id, 18446744073709551615n);
  assert.deepEqual(payload.conflict, conflict);

  const restored = TachibanaError.fromUnknown(payload);
  assert.equal(restored.code, "AlreadyInstalled");
  assert.equal(restored.requestId, 18446744073709551615n);
  assert.deepEqual(restored.conflict, conflict);
});

test("prepareFollowerArgs wraps binary payloads as Blob and stringifies URLs", () => {
  const bytes = new Uint8Array([1, 2, 3, 4]);
  const [wrapped] = prepareFollowerArgs("install", [bytes, { replace: "id-1" }]);
  assert.ok(wrapped instanceof Blob);
  assert.equal(wrapped.size, 4);

  const [urlStr] = prepareFollowerArgs("installSudachi", [
    new URL("https://example.com/system.dic.gz"),
    { decompression: "auto" },
  ]);
  assert.equal(urlStr, "https://example.com/system.dic.gz");

  const readArgs = [{ text: contractV2Fixture.tap.text, position: contractV2Fixture.tap.position }];
  assert.equal(prepareFollowerArgs("lookupWords", readArgs), readArgs);
  assert.equal(prepareFollowerArgs("resolve", readArgs), readArgs);
});

test("protocol sets keep handle-dependent, idempotent, and mutating methods disjoint", () => {
  assert.equal(RPC_PROTOCOL_VERSION, 2);
  assert.equal(HOST_CONTRACT_SCHEMA_VERSION, 2);
  assert.equal(IDEMPOTENT_READ_METHODS.has("lookupWords"), true);
  assert.equal(IDEMPOTENT_READ_METHODS.has("resolve"), true);
  assert.equal(IDEMPOTENT_READ_METHODS.has("loadSelected"), false);
  assert.equal(IDEMPOTENT_READ_METHODS.has("releaseResolution"), false);
  assert.equal(HANDLE_DEPENDENT_METHODS.has("loadSelected"), true);
  assert.equal(HANDLE_DEPENDENT_METHODS.has("releaseResolution"), true);

  for (const method of Object.keys(MUTATION_CHANGE_REASON)) {
    assert.equal(
      IDEMPOTENT_READ_METHODS.has(method),
      false,
      `mutating method ${method} must not be marked idempotent`,
    );
    assert.equal(
      HANDLE_DEPENDENT_METHODS.has(method),
      false,
      `mutating method ${method} must not be marked handle-dependent`,
    );
  }
});

test("shared OPFS lock rejects legacy v1 leader before dispatching any RPC", async () => {
  const bus = new MockBroadcastBus();
  const locks = new MockLockManager();
  const dir = "shared-dir";
  const expectedLock = `tachibana:leader:${dir}`;

  // Simulate an older v1 leader holding the shared OPFS lock and answering without version fields.
  let releaseOldLeader;
  const oldLeaderChannel = bus.createChannel(`tachibana:rpc:${dir}`);
  const receivedRpcRequests = [];
  oldLeaderChannel.onmessage = ({ data }) => {
    if (data.kind === "ping") {
      oldLeaderChannel.postMessage({ kind: "leader-ready", leaderId: "legacy-v1-leader" });
    } else if (data.kind === "rpc-req") {
      receivedRpcRequests.push(data);
    }
  };
  void locks.request(expectedLock, {}, () => new Promise((resolve) => { releaseOldLeader = resolve; }));

  const { createWorker } = createMockWorkerFactory();
  await assert.rejects(
    () =>
      Coordinator.open({
        storage: "opfs",
        directory: dir,
        transport: {
          locks,
          createChannel: (name) => bus.createChannel(name),
          createWorker,
        },
      }),
    (err) => err instanceof TachibanaError && err.code === "UnsupportedContractVersion",
  );

  assert.equal(receivedRpcRequests.length, 0);
  assert.ok(locks.requestedNames.includes(expectedLock));
  oldLeaderChannel.close();
  releaseOldLeader();
});

test("new v2 leader rejects legacy v1 and mismatched-version followers before worker dispatch", async () => {
  const bus = new MockBroadcastBus();
  const locks = new MockLockManager();
  const dir = "v2-leader-dir";
  const { createWorker, workers } = createMockWorkerFactory();

  const leader = await Coordinator.open({
    storage: "opfs",
    directory: dir,
    transport: {
      locks,
      createChannel: (name) => bus.createChannel(name),
      createWorker,
    },
  });
  assert.equal(leader.isLeader, true);
  assert.equal(leader.lockName, `tachibana:leader:${dir}`);

  const legacyPeer = bus.createChannel(`tachibana:rpc:${dir}`);
  const responses = [];
  legacyPeer.onmessage = ({ data }) => {
    responses.push(data);
  };

  // Legacy v1 follower omits rpcVersion and contractSchemaVersion.
  legacyPeer.postMessage({
    kind: "rpc-req",
    from: "legacy-tab",
    reqId: "legacy-1",
    method: "lookupWords",
    args: [{ request_id: 11n, text: "🍡生", position: 2, unit: "Utf16CodeUnits" }],
  });
  // Future v3 peer sends mismatched versions.
  legacyPeer.postMessage({
    kind: "rpc-req",
    from: "legacy-tab",
    reqId: "future-1",
    rpcVersion: 3,
    contractSchemaVersion: 3,
    method: "lookupWords",
    args: [{ request_id: 12n, text: "🍡生", position: 2, unit: "Utf16CodeUnits" }],
  });

  await new Promise((r) => setTimeout(r, 20));
  assert.equal(workers[0].calls.length, 0, "incompatible RPCs must never reach the worker");
  const legacyRes = responses.find((m) => m.kind === "rpc-res" && m.reqId === "legacy-1");
  const futureRes = responses.find((m) => m.kind === "rpc-res" && m.reqId === "future-1");
  assert.equal(legacyRes.ok, false);
  assert.equal(legacyRes.error.code, "UnsupportedContractVersion");
  assert.equal(legacyRes.error.request_id, 11n);
  assert.equal(futureRes.ok, false);
  assert.equal(futureRes.error.code, "UnsupportedContractVersion");
  assert.equal(futureRes.error.request_id, 12n);

  legacyPeer.close();
  await leader.close();
});

test("worker restart and dictionary reconfiguration invalidate resolution handles", async () => {
  const { createWorker, workers } = createMockWorkerFactory();
  const coord = await Coordinator.open({
    storage: "memory",
    directory: "mem",
    transport: { createWorker },
  });

  const resolved = await coord.call("resolve", [
    {
      schema_version: 2,
      request_id: 18446744073709551615n,
      text: contractV2Fixture.tap.text,
      position: contractV2Fixture.tap.position,
      unit: contractV2Fixture.tap.unit,
      ruby: [],
    },
  ]);

  // Dictionary reconfiguration rotates the session generation -> ForeignResolution.
  await coord.call("setEnabled", ["dict-1", true]);
  await assert.rejects(
    () =>
      coord.call("loadSelected", [
        {
          schema_version: 2,
          request_id: 21n,
          resolution_id: resolved.resolution_id,
          word_ids: [resolved.words[0].id],
        },
      ]),
    (err) => err instanceof TachibanaError && err.code === "ForeignResolution" && err.requestId === 21n,
  );

  // Resolve again, then restart worker -> handle bound to previous worker generation is rejected before dispatch.
  const second = await coord.call("resolve", [
    {
      schema_version: 2,
      request_id: 22n,
      text: contractV2Fixture.tap.text,
      position: contractV2Fixture.tap.position,
      unit: contractV2Fixture.tap.unit,
      ruby: [],
    },
  ]);
  const oldGen = coord.workerGeneration;
  await coord.restartWorker();
  assert.notEqual(coord.workerGeneration, oldGen);
  assert.equal(workers.length, 2);

  await assert.rejects(
    () =>
      coord.call("loadSelected", [
        {
          schema_version: 2,
          request_id: 23n,
          resolution_id: second.resolution_id,
          word_ids: [second.words[0].id],
        },
      ]),
    (err) => err instanceof TachibanaError && err.code === "ForeignResolution" && err.requestId === 23n,
  );
  await assert.rejects(
    () => coord.call("releaseResolution", [second.resolution_id]),
    (err) => err instanceof TachibanaError && err.code === "ForeignResolution",
  );
  assert.equal(
    workers[1].calls.length,
    0,
    "handles from a previous worker generation must be rejected before worker dispatch",
  );

  await coord.close();
});

test("leader failover replays lookupWords but never replays handle-dependent operations", async () => {
  const bus = new MockBroadcastBus();
  const locks = new MockLockManager();
  const dir = "failover-dir";
  let stallOnLeader1 = false;
  const { createWorker, workers } = createMockWorkerFactory({
    onRpc({ worker, msg }) {
      if (worker.workerGen === "worker-gen-1" && stallOnLeader1 && msg.method !== "pauseStorage") {
        // Hold responses to simulate leader death mid-flight.
        return true;
      }
      return false;
    },
  });

  const transport = {
    locks,
    createChannel: (name) => bus.createChannel(name),
    createWorker,
  };
  const leader1 = await Coordinator.open({ storage: "opfs", directory: dir, transport });
  const follower = await Coordinator.open({ storage: "opfs", directory: dir, transport });
  assert.equal(leader1.isLeader, true);
  assert.equal(follower.isLeader, false);
  assert.equal(follower.workerGeneration, leader1.workerGeneration);

  const resolved = await follower.call("resolve", [
    {
      schema_version: 2,
      request_id: 18446744073709551615n,
      text: contractV2Fixture.tap.text,
      position: contractV2Fixture.tap.position,
      unit: contractV2Fixture.tap.unit,
      ruby: [],
    },
  ]);

  // Stall leader 1, send an in-flight handle-dependent loadSelected and an idempotent lookupWords, then drop leader 1.
  stallOnLeader1 = true;
  const inflightLoad = follower.call("loadSelected", [
    {
      schema_version: 2,
      request_id: 31n,
      resolution_id: resolved.resolution_id,
      word_ids: [resolved.words[0].id],
    },
  ]);
  const inflightWords = follower.call("lookupWords", [
    {
      schema_version: 2,
      request_id: 32n,
      text: contractV2Fixture.tap.text,
      position: contractV2Fixture.tap.position,
      unit: contractV2Fixture.tap.unit,
      ruby: [],
    },
  ]);

  await leader1.close();

  await assert.rejects(
    () => inflightLoad,
    (err) => err instanceof TachibanaError && err.code === "ForeignResolution" && err.requestId === 31n,
  );
  const replayedWords = await inflightWords;
  assert.equal(replayedWords.request_id, 32n);
  assert.equal(follower.isLeader, true);
  assert.equal(workers.length, 2);
  assert.deepEqual(
    workers[1].calls.map((c) => c.method),
    ["lookupWords"],
    "replacement owner must only receive the replayed lookupWords, never loadSelected",
  );

  // Subsequent calls using the old handle must be rejected before dispatch to worker 2.
  await assert.rejects(
    () =>
      follower.call("loadSelected", [
        {
          schema_version: 2,
          request_id: 33n,
          resolution_id: resolved.resolution_id,
          word_ids: [resolved.words[0].id],
        },
      ]),
    (err) => err instanceof TachibanaError && err.code === "ForeignResolution" && err.requestId === 33n,
  );
  await assert.rejects(
    () => follower.call("releaseResolution", [resolved.resolution_id]),
    (err) => err instanceof TachibanaError && err.code === "ForeignResolution",
  );
  assert.deepEqual(
    workers[1].calls.map((c) => c.method),
    ["lookupWords"],
  );

  await follower.close();
});

const settle = () => new Promise((resolve) => setImmediate(resolve));
const isError = (code) => (err) => err instanceof TachibanaError && err.code === code;

/** Leader and follower over one directory, with the mock worker's `onRpc` hook. */
async function openPair(directory, onRpc) {
  const bus = new MockBroadcastBus();
  const locks = new MockLockManager();
  const { createWorker, workers } = createMockWorkerFactory({ onRpc });
  const channels = [];
  const transport = {
    locks,
    createChannel: (name) => {
      const channel = bus.createChannel(name);
      channels.push(channel);
      return channel;
    },
    createWorker,
  };
  const leader = await Coordinator.open({ storage: "opfs", directory, transport });
  const follower = await Coordinator.open({ storage: "opfs", directory, transport });
  return { leader, follower, workers, leaderChannel: channels[0] };
}

test("a crashed worker is replaced on the next call from any tab", async () => {
  let crash = true;
  const { leader, follower, workers } = await openPair("crash-dir", ({ msg }) => crash && msg.method === "install");

  const install = follower.call("install", [new Uint8Array([1])]);
  await settle();
  workers[0].onerror({ message: "unreachable" });
  await assert.rejects(install, isError("WorkerClosed"));
  crash = false;

  await Promise.all([follower.call("list"), leader.call("list")]);
  assert.equal(workers.length, 2, "concurrent calls must share one replacement worker");
  assert.equal(leader.workerGeneration, "worker-gen-2");
  assert.equal(follower.workerGeneration, "worker-gen-2");

  // A late error of the replaced worker must not touch the new one.
  workers[0].onerror?.({ message: "late" });
  await leader.call("list");
  assert.equal(workers.length, 2);

  await follower.close();
  await leader.close();
});

test("a replacement worker that fails to start is retried by the next call", async () => {
  const { createWorker, workers } = createMockWorkerFactory();
  let failures = 0;
  const transport = {
    locks: new MockLockManager(),
    createChannel: (name) => new MockBroadcastBus().createChannel(name),
    createWorker: () => {
      const worker = createWorker();
      if (failures > 0) {
        failures -= 1;
        worker.postMessage = () => queueMicrotask(() => worker.onerror({ message: "crashed on start" }));
      }
      return worker;
    },
  };
  const coord = await Coordinator.open({ storage: "opfs", directory: "retry-dir", transport });
  failures = 1;
  workers[0].onerror({ message: "unreachable" });
  await assert.rejects(coord.call("list"), isError("WorkerClosed"));
  await coord.call("list");
  assert.equal(workers.length, 3);
  await coord.close();
});

test("a crash in memory mode is reported instead of continuing with an empty installation", async () => {
  const { createWorker, workers } = createMockWorkerFactory();
  const coord = await Coordinator.open({ storage: "memory", directory: "mem", transport: { createWorker } });
  workers[0].onerror({ message: "unreachable" });
  await assert.rejects(coord.call("list"), isError("WorkerClosed"));
  assert.equal(workers.length, 1);
  await coord.restartWorker();
  await coord.call("list");
  assert.equal(workers.length, 2);
  await coord.close();
});

test("a call to a leader tab that stops answering is rejected", async (t) => {
  t.mock.timers.enable({ apis: ["setInterval"] });
  const { leader, follower, leaderChannel } = await openPair("frozen-dir");
  const onmessage = leaderChannel.onmessage;
  leaderChannel.onmessage = null;

  let outcome = null;
  const call = follower.call("list").catch((err) => (outcome = err));
  // One late timer, as after the device slept, is not enough.
  t.mock.timers.tick(3_000);
  await settle();
  assert.equal(outcome, null);
  for (let i = 0; i < 10; i++) {
    t.mock.timers.tick(3_000);
    await settle();
  }
  assert.ok(isError("LeaderDisconnected")(outcome), String(outcome));
  await call;

  // The leader is back: calls work again.
  leaderChannel.onmessage = onmessage;
  await follower.call("list");
  await follower.close();
  await leader.close();
});

test("a busy leader tab that still answers pings keeps its calls", async (t) => {
  t.mock.timers.enable({ apis: ["setInterval"] });
  let finish = null;
  const { leader, follower } = await openPair("busy-dir", ({ msg, reply }) => {
    if (msg.method !== "install") return false;
    finish = () => reply({ kind: "res", id: msg.id, ok: true, value: "installed" });
    return true;
  });
  const install = follower.call("install", [new Uint8Array([1])]);
  for (let i = 0; i < 100; i++) {
    t.mock.timers.tick(3_000);
    await settle();
  }
  finish();
  assert.equal(await install, "installed");
  await follower.close();
  await leader.close();
});
