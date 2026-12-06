import { TachibanaError } from "./error.js";
import {
  IDEMPOTENT_READ_METHODS,
  MUTATION_CHANGE_REASON,
  type BroadcastMessage,
  type ChangeEvent,
  type ChangeReason,
  type RpcMethod,
  type WorkerInboundMessage,
  type WorkerInitConfig,
  type WorkerOutboundMessage,
} from "./protocol.js";

const LEADER_WAIT_TIMEOUT_MS = 15_000;
const PING_INTERVAL_MS = 100;
const PAUSE_TIMEOUT_MS = 1_000;

interface PendingCall {
  readonly method: RpcMethod;
  readonly args: unknown[];
  readonly onProgress?: (progress: unknown) => void;
  resolve: (value: unknown) => void;
  reject: (err: unknown) => void;
}

export interface CoordinatorOptions {
  readonly storage: "opfs" | "memory";
  readonly directory: string;
  readonly initialCapacity?: number;
  readonly autoLoadSudachi?: boolean;
  readonly workerUrl?: string | URL;
  readonly wasmUrl?: string | URL;
}

/**
 * Coordinates Worker ownership across tabs for OPFS `sahpool`.
 *
 * - In `"memory"` mode (or without Web Locks / `BroadcastChannel`), runs an isolated local Worker.
 * - In `"opfs"` mode, elects one leader tab via `navigator.locks` to own the Dedicated Worker and
 *   proxies calls from follower tabs over `BroadcastChannel`. If the leader tab closes or crashes,
 *   a standby follower automatically acquires the lock, spawns a Worker, and replays idempotent reads.
 */
export class Coordinator {
  readonly tabId: string;
  private readonly opts: CoordinatorOptions;
  private readonly lockName: string;
  private readonly channelName: string;

  private role: "isolated" | "leader" | "follower" | "closed" = "follower";
  private worker: Worker | null = null;
  private workerReady: Promise<void> | null = null;
  private channel: BroadcastChannel | null = null;
  private releaseLock: (() => void) | null = null;
  private standbyAbort: AbortController | null = null;

  private nextId = 1;
  private readonly localPending = new Map<string, PendingCall>();
  private readonly followerPending = new Map<string, PendingCall>();
  private readonly changeListeners = new Set<(event: ChangeEvent) => void>();
  private leaderReadyWaiters: Array<() => void> = [];
  private activeLeaderId: string | null = null;

  private constructor(opts: CoordinatorOptions) {
    this.opts = opts;
    this.tabId =
      typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
        ? crypto.randomUUID()
        : `${Date.now()}-${Math.random().toString(36).slice(2)}`;
    this.lockName = `tachibana:leader:${opts.directory}`;
    this.channelName = `tachibana:rpc:${opts.directory}`;
  }

  static async open(opts: CoordinatorOptions): Promise<Coordinator> {
    const coord = new Coordinator(opts);
    await coord.start();
    return coord;
  }

  get isLeader(): boolean {
    return this.role === "leader" || this.role === "isolated";
  }

  onChange(listener: (event: ChangeEvent) => void): () => void {
    this.changeListeners.add(listener);
    return () => {
      this.changeListeners.delete(listener);
    };
  }

  private emitChange(reason: ChangeReason, sourceTabId: string): void {
    const event: ChangeEvent = { reason, sourceTabId };
    for (const listener of this.changeListeners) {
      try {
        listener(event);
      } catch {
        // Isolate user listener errors from RPC plumbing.
      }
    }
  }

  private async start(): Promise<void> {
    const canCoordinate =
      this.opts.storage === "opfs" &&
      typeof navigator !== "undefined" &&
      typeof navigator.locks?.request === "function" &&
      typeof BroadcastChannel === "function";

    if (!canCoordinate) {
      this.role = "isolated";
      await this.spawnAndInitWorker();
      return;
    }

    this.channel = new BroadcastChannel(this.channelName);
    this.channel.onmessage = (event: MessageEvent<BroadcastMessage>) => {
      this.handleBroadcast(event.data);
    };

    const wonImmediately = await this.tryAcquireLeadershipNow();
    if (wonImmediately) {
      await this.workerReady;
      return;
    }

    this.role = "follower";
    this.startStandbyElection();
    await this.waitForLeader();
  }

  /** Probes Web Locks without blocking; if available, holds the lock until `close()`. */
  private tryAcquireLeadershipNow(): Promise<boolean> {
    return new Promise<boolean>((resolveProbe) => {
      void navigator.locks.request(this.lockName, { ifAvailable: true }, async (lock) => {
        if (!lock) {
          resolveProbe(false);
          return;
        }
        const held = new Promise<void>((release) => {
          this.releaseLock = release;
        });
        this.promoteToLeader();
        resolveProbe(true);
        await held;
      });
    });
  }

  /** Enqueues a standby lock request so the browser wakes this tab if the leader dies. */
  private startStandbyElection(): void {
    this.standbyAbort = new AbortController();
    navigator.locks
      .request(this.lockName, { signal: this.standbyAbort.signal }, async () => {
        if (this.role === "closed") return;
        const held = new Promise<void>((release) => {
          this.releaseLock = release;
        });
        this.promoteToLeader();
        await held;
      })
      .catch((err: unknown) => {
        // AbortError is expected when `close()` cancels the standby lock request.
        if (err instanceof DOMException && err.name === "AbortError") return;
      });
  }

  private promoteToLeader(): void {
    if (this.role === "closed") {
      this.releaseLock?.();
      this.releaseLock = null;
      return;
    }
    this.role = "leader";
    this.activeLeaderId = this.tabId;
    this.workerReady = this.spawnAndInitWorker()
      .then(() => {
        if (this.role !== "leader") return;
        this.postBroadcast({ kind: "leader-ready", leaderId: this.tabId });
        this.resolveLeaderWaiters();
        this.handleFailoverPendingCalls();
      })
      .catch((err) => {
        // If worker initialization fails, release leadership and reject waiters.
        for (const pending of this.followerPending.values()) {
          pending.reject(TachibanaError.fromUnknown(err));
        }
        this.followerPending.clear();
        throw err;
      });
  }

  private waitForLeader(): Promise<void> {
    if (this.role === "leader" && this.workerReady) {
      return this.workerReady;
    }
    if (this.activeLeaderId !== null) {
      return Promise.resolve();
    }
    return new Promise<void>((resolve, reject) => {
      const done = () => {
        clearInterval(pingTimer);
        clearTimeout(timeoutTimer);
        resolve();
      };
      this.leaderReadyWaiters.push(done);
      this.postBroadcast({ kind: "ping", from: this.tabId });
      const pingTimer = setInterval(() => {
        if (this.role === "closed") {
          clearInterval(pingTimer);
          clearTimeout(timeoutTimer);
          reject(new TachibanaError("WorkerClosed", "Client was closed while waiting for leader"));
          return;
        }
        if (this.role === "leader" || this.activeLeaderId !== null) {
          done();
          return;
        }
        this.postBroadcast({ kind: "ping", from: this.tabId });
      }, PING_INTERVAL_MS);
      const timeoutTimer = setTimeout(() => {
        clearInterval(pingTimer);
        this.leaderReadyWaiters = this.leaderReadyWaiters.filter((fn) => fn !== done);
        reject(
          new TachibanaError(
            "LeaderDisconnected",
            `Timed out waiting for leader tab on OPFS directory "${this.opts.directory}"`,
          ),
        );
      }, LEADER_WAIT_TIMEOUT_MS);
    });
  }

  private resolveLeaderWaiters(): void {
    const waiters = this.leaderReadyWaiters;
    this.leaderReadyWaiters = [];
    for (const resolve of waiters) {
      resolve();
    }
  }

  private spawnWorker(): Worker {
    if (this.opts.workerUrl) {
      return new Worker(this.opts.workerUrl, { type: "module" });
    }
    // Static URL literal enables Vite, Webpack, and Rspack static analysis.
    return new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
  }

  private async spawnAndInitWorker(): Promise<void> {
    const worker = this.spawnWorker();
    this.worker = worker;

    worker.onmessage = (event: MessageEvent<WorkerOutboundMessage>) => {
      this.handleWorkerMessage(event.data);
    };
    worker.onerror = (event: ErrorEvent) => {
      const err = new TachibanaError(
        "WorkerClosed",
        event.message || "Dedicated Worker crashed unexpectedly",
      );
      this.rejectAllLocalPending(err);
    };

    const config: WorkerInitConfig = {
      storage: this.opts.storage,
      directory: this.opts.directory,
      initialCapacity: this.opts.initialCapacity,
      wasmUrl: this.opts.wasmUrl?.toString(),
      autoLoadSudachi: this.opts.autoLoadSudachi,
    };
    await this.sendToWorker({ kind: "init", id: this.allocId(), config });
  }

  private allocId(): string {
    const id = `${this.tabId}:${this.nextId}`;
    this.nextId += 1;
    return id;
  }

  private sendToWorker(
    message: WorkerInboundMessage,
    onProgress?: (progress: unknown) => void,
    transfer?: Transferable[],
  ): Promise<unknown> {
    const worker = this.worker;
    if (!worker) {
      return Promise.reject(new TachibanaError("WorkerClosed", "Dedicated Worker is not running"));
    }
    return new Promise<unknown>((resolve, reject) => {
      this.localPending.set(message.id, {
        method: message.kind === "rpc" ? message.method : "status",
        args: message.kind === "rpc" ? message.args : [],
        onProgress,
        resolve,
        reject,
      });
      if (transfer && transfer.length > 0) {
        worker.postMessage(message, transfer);
      } else {
        worker.postMessage(message);
      }
    });
  }

  private handleWorkerMessage(msg: WorkerOutboundMessage): void {
    const pending = this.localPending.get(msg.id);
    if (!pending) return;
    if (msg.kind === "progress") {
      pending.onProgress?.(msg.progress);
      return;
    }
    this.localPending.delete(msg.id);
    if (msg.ok) {
      pending.resolve(msg.value);
    } else {
      pending.reject(TachibanaError.fromUnknown(msg.error));
    }
  }

  private rejectAllLocalPending(err: TachibanaError): void {
    for (const pending of this.localPending.values()) {
      pending.reject(err);
    }
    this.localPending.clear();
  }

  private postBroadcast(msg: BroadcastMessage): void {
    try {
      this.channel?.postMessage(msg);
    } catch {
      // Channel already closed.
    }
  }

  private handleBroadcast(msg: BroadcastMessage): void {
    if (this.role === "closed") return;

    switch (msg.kind) {
      case "ping": {
        if (this.role === "leader" && this.workerReady) {
          void this.workerReady.then(() => {
            if (this.role === "leader") {
              this.postBroadcast({ kind: "leader-ready", leaderId: this.tabId });
            }
          });
        }
        break;
      }
      case "leader-ready": {
        const previousLeader = this.activeLeaderId;
        this.activeLeaderId = msg.leaderId;
        this.resolveLeaderWaiters();
        if (this.role === "follower" && previousLeader !== null && previousLeader !== msg.leaderId) {
          this.handleFailoverPendingCalls();
        }
        break;
      }
      case "changed": {
        this.emitChange(msg.reason, msg.from);
        break;
      }
      case "rpc-req": {
        if (this.role !== "leader") return;
        void this.proxyFollowerRequest(msg.from, msg.reqId, msg.method, msg.args);
        break;
      }
      case "rpc-progress": {
        if (msg.to !== this.tabId) return;
        this.followerPending.get(msg.reqId)?.onProgress?.(msg.progress);
        break;
      }
      case "rpc-res": {
        if (msg.to !== this.tabId) return;
        const pending = this.followerPending.get(msg.reqId);
        if (!pending) return;
        this.followerPending.delete(msg.reqId);
        if (msg.ok) {
          pending.resolve(msg.value);
        } else {
          pending.reject(TachibanaError.fromUnknown(msg.error));
        }
        break;
      }
    }
  }

  private async proxyFollowerRequest(
    fromTabId: string,
    reqId: string,
    method: RpcMethod,
    args: unknown[],
  ): Promise<void> {
    try {
      if (this.workerReady) {
        await this.workerReady;
      }
      const value = await this.sendToWorker(
        { kind: "rpc", id: this.allocId(), method, args },
        (progress) => {
          this.postBroadcast({
            kind: "rpc-progress",
            to: fromTabId,
            reqId,
            progress,
          });
        },
      );
      this.postBroadcast({ kind: "rpc-res", to: fromTabId, reqId, ok: true, value });
      const changeReason = MUTATION_CHANGE_REASON[method];
      if (changeReason) {
        this.postBroadcast({ kind: "changed", from: fromTabId, reason: changeReason });
        this.emitChange(changeReason, fromTabId);
      }
    } catch (err) {
      this.postBroadcast({
        kind: "rpc-res",
        to: fromTabId,
        reqId,
        ok: false,
        error: TachibanaError.fromUnknown(err).toPayload(),
      });
    }
  }

  /** Replays idempotent reads and fails non-idempotent writes after a leader change. */
  private handleFailoverPendingCalls(): void {
    const entries = [...this.followerPending.entries()];
    this.followerPending.clear();

    for (const [, pending] of entries) {
      if (!IDEMPOTENT_READ_METHODS.has(pending.method)) {
        pending.reject(
          new TachibanaError(
            "LeaderDisconnected",
            `Leader tab disconnected while "${pending.method}" was in progress`,
          ),
        );
        continue;
      }
      this.call(pending.method, pending.args, pending.onProgress).then(
        pending.resolve,
        pending.reject,
      );
    }
  }

  /**
   * Executes an RPC method either directly on the local Worker (leader/isolated) or via
   * `BroadcastChannel` (follower), wrapping raw large buffers as `Blob` across tabs.
   */
  async call<T>(
    method: RpcMethod,
    args: unknown[] = [],
    onProgress?: (progress: unknown) => void,
  ): Promise<T> {
    if (this.role === "closed") {
      throw new TachibanaError("WorkerClosed", "Tachibana client is closed");
    }

    if (this.role === "leader" || this.role === "isolated") {
      if (this.workerReady) {
        await this.workerReady;
      }
      const value = await this.sendToWorker(
        { kind: "rpc", id: this.allocId(), method, args },
        onProgress,
      );
      const changeReason = MUTATION_CHANGE_REASON[method];
      if (changeReason) {
        if (this.role === "leader") {
          this.postBroadcast({ kind: "changed", from: this.tabId, reason: changeReason });
        }
        this.emitChange(changeReason, this.tabId);
      }
      return value as T;
    }

    // Follower path: avoid cloning huge raw TypedArrays over BroadcastChannel by wrapping in a Blob.
    const preparedArgs = prepareFollowerArgs(method, args);
    const reqId = this.allocId();
    return await new Promise<T>((resolve, reject) => {
      this.followerPending.set(reqId, {
        method,
        args: preparedArgs,
        onProgress,
        resolve: resolve as (v: unknown) => void,
        reject,
      });
      this.postBroadcast({
        kind: "rpc-req",
        from: this.tabId,
        reqId,
        method,
        args: preparedArgs,
      });
    });
  }

  /**
   * Aborts a blocking import by terminating the Dedicated Worker, restarting it cleanly,
   * and letting `HostInstaller::open_store` run garbage collection on partial snapshots.
   */
  async restartWorker(): Promise<void> {
    if (this.role === "closed") {
      throw new TachibanaError("WorkerClosed", "Tachibana client is closed");
    }
    if (this.role === "follower") {
      throw new TachibanaError(
        "InvalidArgument",
        "cancelImport() can only terminate the worker from the active leader tab",
      );
    }
    this.worker?.terminate();
    this.worker = null;
    this.rejectAllLocalPending(new TachibanaError("Cancelled", "Import cancelled by worker reset"));
    this.workerReady = this.spawnAndInitWorker();
    await this.workerReady;
    if (this.role === "leader") {
      this.postBroadcast({ kind: "leader-ready", leaderId: this.tabId });
    }
  }

  /** Cleanly pauses OPFS handles, terminates any local Worker, and releases cross-tab locks. */
  async close(): Promise<void> {
    if (this.role === "closed") return;
    const prevRole = this.role;
    this.role = "closed";

    this.standbyAbort?.abort();
    this.standbyAbort = null;

    if ((prevRole === "leader" || prevRole === "isolated") && this.worker) {
      try {
        await Promise.race([
          this.sendToWorker({ kind: "rpc", id: this.allocId(), method: "pauseStorage", args: [] }),
          new Promise<void>((resolve) => setTimeout(resolve, PAUSE_TIMEOUT_MS)),
        ]);
      } catch {
        // Best-effort pause before terminating the worker.
      }
      this.worker.terminate();
      this.worker = null;
    }

    const closedErr = new TachibanaError("WorkerClosed", "Tachibana client closed");
    this.rejectAllLocalPending(closedErr);
    for (const pending of this.followerPending.values()) {
      pending.reject(closedErr);
    }
    this.followerPending.clear();

    this.channel?.close();
    this.channel = null;
    this.changeListeners.clear();

    this.releaseLock?.();
    this.releaseLock = null;
  }
}

/** Converts large binary arguments to `Blob` for lighter structured cloning across tabs. */
export function prepareFollowerArgs(method: RpcMethod, args: unknown[]): unknown[] {
  if (method !== "install" && method !== "installSudachi") {
    return args;
  }
  const [source, ...rest] = args;
  if (source instanceof Uint8Array) {
    return [new Blob([source as BlobPart]), ...rest];
  }
  if (source instanceof ArrayBuffer) {
    return [new Blob([source]), ...rest];
  }
  if (source instanceof URL) {
    return [source.toString(), ...rest];
  }
  return args;
}
