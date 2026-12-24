import { TachibanaError } from "./error.js";
import {
  HANDLE_DEPENDENT_METHODS,
  HOST_CONTRACT_SCHEMA_VERSION,
  IDEMPOTENT_READ_METHODS,
  MUTATION_CHANGE_REASON,
  RPC_PROTOCOL_VERSION,
  type BroadcastMessage,
  type ChangeEvent,
  type ChangeReason,
  type RpcMethod,
  type WorkerInboundMessage,
  type WorkerInitConfig,
  type WorkerInitResult,
  type WorkerOutboundMessage,
} from "./protocol.js";

const LEADER_WAIT_TIMEOUT_MS = 15_000;
const PING_INTERVAL_MS = 100;
const PAUSE_TIMEOUT_MS = 1_000;
/** How often a follower with calls in flight checks that the leader tab still answers. */
const LEADER_CHECK_INTERVAL_MS = 3_000;
/** Unanswered checks in a row before the calls fail. Counting checks, not time, survives a sleeping device. */
const LEADER_CHECK_MISSES = 5;
const MAX_TRACKED_RESOLUTIONS = 512;

interface PendingCall {
  readonly method: RpcMethod;
  readonly args: unknown[];
  readonly onProgress?: (progress: unknown) => void;
  resolve: (value: unknown) => void;
  reject: (err: unknown) => void;
}

interface ResolutionHandleLike {
  readonly generation: string;
  readonly sequence: bigint;
}

export interface WorkerLike {
  onmessage: ((event: MessageEvent<WorkerOutboundMessage>) => void) | null;
  onerror: ((event: ErrorEvent) => void) | null;
  postMessage(message: unknown, transfer?: Transferable[]): void;
  terminate(): void;
}

export interface BroadcastChannelLike {
  onmessage: ((event: MessageEvent<BroadcastMessage>) => void) | null;
  postMessage(message: unknown): void;
  close(): void;
}

export interface LockManagerLike {
  request(
    name: string,
    options: LockOptions,
    callback: (lock: Lock | null) => Promise<void> | void,
  ): Promise<unknown>;
}

/** Optional transport hooks for deterministic protocol and failover testing. */
export interface CoordinatorTransport {
  readonly createWorker?: () => WorkerLike;
  readonly createChannel?: (name: string) => BroadcastChannelLike;
  readonly locks?: LockManagerLike;
}

export interface CoordinatorOptions {
  readonly storage: "opfs" | "memory";
  readonly directory: string;
  readonly initialCapacity?: number;
  readonly autoLoadSudachi?: boolean;
  readonly workerUrl?: string | URL;
  readonly wasmUrl?: string | URL;
  readonly transport?: CoordinatorTransport;
}

interface LeaderWaiter {
  resolve: () => void;
  reject: (err: TachibanaError) => void;
}

function isResolutionHandle(value: unknown): value is ResolutionHandleLike {
  return (
    typeof value === "object" &&
    value !== null &&
    "generation" in value &&
    typeof (value as { generation: unknown }).generation === "string" &&
    "sequence" in value &&
    typeof (value as { sequence: unknown }).sequence === "bigint"
  );
}

function handleKey(id: ResolutionHandleLike): string {
  return `${id.generation}:${id.sequence.toString()}`;
}

function extractRequestId(args: unknown[]): bigint | undefined {
  const first = args[0];
  if (
    typeof first === "object" &&
    first !== null &&
    "request_id" in first &&
    typeof (first as { request_id: unknown }).request_id === "bigint"
  ) {
    return (first as { request_id: bigint }).request_id;
  }
  return undefined;
}

function extractResolutionHandle(method: RpcMethod, args: unknown[]): ResolutionHandleLike | null {
  if (method === "loadSelected") {
    const first = args[0];
    if (typeof first === "object" && first !== null && "resolution_id" in first) {
      const id = (first as { resolution_id: unknown }).resolution_id;
      return isResolutionHandle(id) ? id : null;
    }
    return null;
  }
  if (method === "releaseResolution") {
    return isResolutionHandle(args[0]) ? args[0] : null;
  }
  return null;
}

function checkPeerVersions(
  rpcVersion: number | undefined,
  contractSchemaVersion: number | undefined,
  peerRole: "leader" | "follower",
  requestId?: bigint,
): TachibanaError | null {
  if (
    rpcVersion !== RPC_PROTOCOL_VERSION ||
    contractSchemaVersion !== HOST_CONTRACT_SCHEMA_VERSION
  ) {
    return new TachibanaError(
      "UnsupportedContractVersion",
      `Incompatible ${peerRole} protocol version (expected rpc=${RPC_PROTOCOL_VERSION}, contract=${HOST_CONTRACT_SCHEMA_VERSION}; got rpc=${rpcVersion ?? "legacy"}, contract=${contractSchemaVersion ?? "legacy"})`,
      requestId !== undefined ? { requestId } : undefined,
    );
  }
  return null;
}

/**
 * Coordinates Worker ownership across tabs for OPFS `sahpool`.
 *
 * - In `"memory"` mode (or without Web Locks / `BroadcastChannel`), runs an isolated local Worker.
 * - In `"opfs"` mode, elects one leader tab via `navigator.locks` (one shared lock per OPFS
 *   directory across versions) to own the Dedicated Worker and proxies calls from follower tabs
 *   over `BroadcastChannel`. Negotiates RPC and host contract versions before dispatch, binds
 *   resolution handles to the issuing worker generation, and never replays handle-dependent calls
 *   against a replacement owner.
 */
export class Coordinator {
  readonly tabId: string;
  readonly lockName: string;
  readonly channelName: string;
  private readonly opts: CoordinatorOptions;

  private role: "isolated" | "leader" | "follower" | "closed" = "follower";
  private worker: WorkerLike | null = null;
  private workerReady: Promise<void> | null = null;
  private channel: BroadcastChannelLike | null = null;
  private releaseLock: (() => void) | null = null;
  private standbyAbort: AbortController | null = null;

  private nextId = 1;
  private readonly localPending = new Map<string, PendingCall>();
  private readonly followerPending = new Map<string, PendingCall>();
  private readonly changeListeners = new Set<(event: ChangeEvent) => void>();
  private readonly resolutionGenerations = new Map<string, string>();
  private leaderReadyWaiters: LeaderWaiter[] = [];
  private activeLeaderId: string | null = null;
  private activeWorkerGeneration: string | null = null;
  private leaderIncompatibleError: TachibanaError | null = null;
  /** Why the leader has no usable worker; the next call starts another one. */
  private workerFailure: TachibanaError | null = null;
  private leaderCheck: ReturnType<typeof setInterval> | null = null;
  private missedLeaderChecks = 0;

  private constructor(opts: CoordinatorOptions) {
    this.opts = opts;
    this.tabId =
      typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
        ? crypto.randomUUID()
        : `${Date.now()}-${Math.random().toString(36).slice(2)}`;
    // Keep one shared lock per OPFS directory across client versions to prevent OPFS pool conflicts.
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

  /** Worker generation currently serving requests (leader's own worker or negotiated remote leader). */
  get workerGeneration(): string | null {
    return this.activeWorkerGeneration;
  }

  onChange(listener: (event: ChangeEvent) => void): () => void {
    this.changeListeners.add(listener);
    return () => {
      this.changeListeners.delete(listener);
    };
  }

  private getLocks(): LockManagerLike | null {
    if (this.opts.transport?.locks) {
      return this.opts.transport.locks;
    }
    if (typeof navigator !== "undefined" && typeof navigator.locks?.request === "function") {
      return navigator.locks;
    }
    return null;
  }

  private createChannel(name: string): BroadcastChannelLike | null {
    if (this.opts.transport?.createChannel) {
      return this.opts.transport.createChannel(name);
    }
    if (typeof BroadcastChannel === "function") {
      return new BroadcastChannel(name);
    }
    return null;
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

  private recordResolutionHandle(value: unknown, workerGeneration: string | null): void {
    if (!workerGeneration || typeof value !== "object" || value === null || !("resolution_id" in value)) {
      return;
    }
    const id = (value as { resolution_id: unknown }).resolution_id;
    if (!isResolutionHandle(id)) {
      return;
    }
    const key = handleKey(id);
    if (this.resolutionGenerations.has(key)) {
      this.resolutionGenerations.delete(key);
    }
    this.resolutionGenerations.set(key, workerGeneration);
    while (this.resolutionGenerations.size > MAX_TRACKED_RESOLUTIONS) {
      const oldest = this.resolutionGenerations.keys().next().value;
      if (oldest === undefined) break;
      this.resolutionGenerations.delete(oldest);
    }
  }

  private validateHandleForDispatch(method: RpcMethod, args: unknown[]): string | undefined {
    if (!HANDLE_DEPENDENT_METHODS.has(method)) {
      return undefined;
    }
    const handle = extractResolutionHandle(method, args);
    const requestId = extractRequestId(args);
    if (handle) {
      const boundGeneration = this.resolutionGenerations.get(handleKey(handle));
      if (boundGeneration !== undefined && boundGeneration !== this.activeWorkerGeneration) {
        throw new TachibanaError(
          "ForeignResolution",
          `Resolution handle belongs to worker generation "${boundGeneration}", not active generation "${this.activeWorkerGeneration ?? "none"}"`,
          requestId !== undefined ? { requestId } : undefined,
        );
      }
      if (boundGeneration !== undefined) {
        return boundGeneration;
      }
    }
    return this.activeWorkerGeneration ?? undefined;
  }

  private async start(): Promise<void> {
    const locks = this.getLocks();
    const canCoordinate =
      this.opts.storage === "opfs" &&
      locks !== null &&
      (this.opts.transport?.createChannel !== undefined || typeof BroadcastChannel === "function");

    if (!canCoordinate) {
      this.role = "isolated";
      await this.spawnAndInitWorker();
      return;
    }

    this.channel = this.createChannel(this.channelName);
    if (!this.channel) {
      this.role = "isolated";
      await this.spawnAndInitWorker();
      return;
    }
    this.channel.onmessage = (event: MessageEvent<BroadcastMessage>) => {
      this.handleBroadcast(event.data);
    };

    const wonImmediately = await this.tryAcquireLeadershipNow(locks);
    if (wonImmediately) {
      try {
        await this.workerReady;
      } catch (err) {
        await this.close();
        throw err;
      }
      return;
    }

    this.role = "follower";
    this.startStandbyElection(locks);
    try {
      await this.waitForLeader();
    } catch (err) {
      await this.close();
      throw err;
    }
  }

  /** Probes Web Locks without blocking; if available, holds the lock until `close()`. */
  private tryAcquireLeadershipNow(locks: LockManagerLike): Promise<boolean> {
    return new Promise<boolean>((resolveProbe) => {
      void locks.request(this.lockName, { ifAvailable: true }, async (lock) => {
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
  private startStandbyElection(locks: LockManagerLike): void {
    this.standbyAbort = new AbortController();
    locks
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
    this.stopLeaderCheck();
    this.activeLeaderId = this.tabId;
    this.leaderIncompatibleError = null;
    this.startLeaderWorker();
  }

  /** Starts the worker of a leader tab and hands it the calls that waited for one. */
  private startLeaderWorker(): void {
    this.workerReady = this.spawnAndInitWorker()
      .then(() => {
        if (this.role !== "leader" || !this.activeWorkerGeneration) return;
        this.announceLeaderReady();
        this.resolveLeaderWaiters();
        this.handleFailoverPendingCalls();
      })
      .catch((err) => {
        const wrapped = TachibanaError.fromUnknown(err);
        this.rejectLeaderWaiters(wrapped);
        this.rejectAllFollowerPending(wrapped);
        throw wrapped;
      });
  }

  /** Waits for the worker, after starting another one when the last one crashed or did not start. */
  private async ensureWorker(): Promise<void> {
    if (this.workerFailure) {
      if (this.opts.storage === "memory") {
        // Another worker would answer from an empty installation.
        throw new TachibanaError(
          "WorkerClosed",
          `In-memory dictionaries were lost when the worker stopped: ${this.workerFailure.message}`,
        );
      }
      this.workerFailure = null;
      if (this.role === "leader") {
        this.startLeaderWorker();
      } else {
        this.workerReady = this.spawnAndInitWorker();
      }
    }
    await this.workerReady;
  }

  private announceLeaderReady(): void {
    if (!this.activeWorkerGeneration) return;
    this.postBroadcast({
      kind: "leader-ready",
      leaderId: this.tabId,
      rpcVersion: RPC_PROTOCOL_VERSION,
      contractSchemaVersion: HOST_CONTRACT_SCHEMA_VERSION,
      workerGeneration: this.activeWorkerGeneration,
    });
  }

  private waitForLeader(): Promise<void> {
    if (this.role === "leader" && this.workerReady) {
      return this.workerReady;
    }
    if (this.leaderIncompatibleError) {
      return Promise.reject(this.leaderIncompatibleError);
    }
    if (this.activeLeaderId !== null && this.activeWorkerGeneration !== null) {
      return Promise.resolve();
    }
    return new Promise<void>((resolve, reject) => {
      const cleanup = () => {
        clearInterval(pingTimer);
        clearTimeout(timeoutTimer);
      };
      const waiter: LeaderWaiter = {
        resolve: () => {
          cleanup();
          resolve();
        },
        reject: (err: TachibanaError) => {
          cleanup();
          reject(err);
        },
      };
      this.leaderReadyWaiters.push(waiter);
      this.sendPing();
      const pingTimer = setInterval(() => {
        if (this.role === "closed") {
          waiter.reject(new TachibanaError("WorkerClosed", "Client was closed while waiting for leader"));
          return;
        }
        if (this.leaderIncompatibleError) {
          waiter.reject(this.leaderIncompatibleError);
          return;
        }
        if (
          this.role === "leader" ||
          (this.activeLeaderId !== null && this.activeWorkerGeneration !== null)
        ) {
          waiter.resolve();
          return;
        }
        this.sendPing();
      }, PING_INTERVAL_MS);
      const timeoutTimer = setTimeout(() => {
        this.leaderReadyWaiters = this.leaderReadyWaiters.filter((entry) => entry !== waiter);
        waiter.reject(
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
    for (const waiter of waiters) {
      waiter.resolve();
    }
  }

  private rejectLeaderWaiters(err: TachibanaError): void {
    const waiters = this.leaderReadyWaiters;
    this.leaderReadyWaiters = [];
    for (const waiter of waiters) {
      waiter.reject(err);
    }
  }

  private spawnWorker(): WorkerLike {
    if (this.opts.transport?.createWorker) {
      return this.opts.transport.createWorker();
    }
    if (this.opts.workerUrl) {
      return new Worker(this.opts.workerUrl, { type: "module" });
    }
    // Static URL literal enables Vite, Webpack, and Rspack static analysis.
    return new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
  }

  private async spawnAndInitWorker(): Promise<void> {
    const worker = this.spawnWorker();
    this.worker = worker;
    this.workerFailure = null;
    this.activeWorkerGeneration = null;
    try {
      await this.initWorker(worker);
    } catch (err) {
      this.dropWorker(worker, TachibanaError.fromUnknown(err));
      throw err;
    }
  }

  /** Stops a worker that cannot be used any more, unless another one has already replaced it. */
  private dropWorker(worker: WorkerLike, reason: TachibanaError): void {
    if (this.worker !== worker) return;
    worker.terminate();
    this.worker = null;
    this.activeWorkerGeneration = null;
    this.workerFailure = reason;
    this.rejectAllLocalPending(reason);
  }

  private async initWorker(worker: WorkerLike): Promise<void> {
    worker.onmessage = (event: MessageEvent<WorkerOutboundMessage>) => {
      this.handleWorkerMessage(event.data);
    };
    worker.onerror = (event: ErrorEvent) => {
      const err = new TachibanaError(
        "WorkerClosed",
        event.message || "Dedicated Worker crashed unexpectedly",
      );
      this.dropWorker(worker, err);
    };

    const config: WorkerInitConfig = {
      storage: this.opts.storage,
      directory: this.opts.directory,
      initialCapacity: this.opts.initialCapacity,
      wasmUrl: this.opts.wasmUrl?.toString(),
      autoLoadSudachi: this.opts.autoLoadSudachi,
    };
    const initResult = (await this.sendToWorker({
      kind: "init",
      id: this.allocId(),
      config,
    })) as WorkerInitResult | undefined;

    if (
      !initResult ||
      typeof initResult.workerGeneration !== "string" ||
      initResult.workerGeneration.length === 0 ||
      initResult.contractSchemaVersion !== HOST_CONTRACT_SCHEMA_VERSION
    ) {
      throw new TachibanaError(
        "UnsupportedContractVersion",
        `Worker reported unsupported host contract version (expected ${HOST_CONTRACT_SCHEMA_VERSION}, got ${initResult?.contractSchemaVersion ?? "unknown"})`,
      );
    }
    this.activeWorkerGeneration = initResult.workerGeneration;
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

  private rejectAllFollowerPending(err: TachibanaError): void {
    const entries = [...this.followerPending.values()];
    this.followerPending.clear();
    for (const pending of entries) {
      pending.reject(err);
    }
  }

  /**
   * Watches the leader tab while this tab waits for its answers. A tab that the system suspended keeps its lock, so no
   * other tab is elected and the calls would wait forever.
   */
  private startLeaderCheck(): void {
    if (this.leaderCheck !== null) return;
    this.missedLeaderChecks = 0;
    this.sendPing();
    this.leaderCheck = setInterval(() => {
      if (this.followerPending.size === 0) {
        this.stopLeaderCheck();
        return;
      }
      this.missedLeaderChecks += 1;
      if (this.missedLeaderChecks < LEADER_CHECK_MISSES) {
        this.sendPing();
        return;
      }
      this.stopLeaderCheck();
      this.rejectAllFollowerPending(
        new TachibanaError(
          "LeaderDisconnected",
          "The tab that owns the dictionaries does not respond; it may be suspended in the background. " +
            "A write sent to it can still complete when it resumes",
        ),
      );
    }, LEADER_CHECK_INTERVAL_MS);
  }

  private stopLeaderCheck(): void {
    if (this.leaderCheck === null) return;
    clearInterval(this.leaderCheck);
    this.leaderCheck = null;
  }

  private sendPing(): void {
    this.postBroadcast({
      kind: "ping",
      from: this.tabId,
      rpcVersion: RPC_PROTOCOL_VERSION,
      contractSchemaVersion: HOST_CONTRACT_SCHEMA_VERSION,
    });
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
    if (msg.kind !== "ping" && msg.kind !== "rpc-req" && msg.kind !== "changed") {
      this.missedLeaderChecks = 0;
    }

    switch (msg.kind) {
      case "ping": {
        if (this.role === "leader") {
          // At once, also while the worker starts: opening a large installation takes longer than a check.
          this.postBroadcast({ kind: "leader-alive", leaderId: this.tabId });
          this.ensureWorker().then(
            () => {
              if (this.role === "leader") {
                this.announceLeaderReady();
              }
            },
            // The calls that need the worker report the failure.
            () => {},
          );
        }
        break;
      }
      case "leader-alive":
        break;
      case "leader-ready": {
        const versionErr = checkPeerVersions(
          msg.rpcVersion,
          msg.contractSchemaVersion,
          "leader",
        );
        const missingGeneration =
          typeof msg.workerGeneration !== "string" || msg.workerGeneration.length === 0;
        if (versionErr || missingGeneration) {
          const err =
            versionErr ??
            new TachibanaError(
              "UnsupportedContractVersion",
              "Leader did not advertise a worker generation",
            );
          this.activeLeaderId = msg.leaderId;
          this.activeWorkerGeneration = null;
          this.leaderIncompatibleError = err;
          this.rejectLeaderWaiters(err);
          this.rejectAllFollowerPending(err);
          break;
        }
        const previousLeader = this.activeLeaderId;
        const previousGeneration = this.activeWorkerGeneration;
        this.activeLeaderId = msg.leaderId;
        this.activeWorkerGeneration = msg.workerGeneration;
        this.leaderIncompatibleError = null;
        this.resolveLeaderWaiters();
        if (
          this.role === "follower" &&
          ((previousLeader !== null && previousLeader !== msg.leaderId) ||
            (previousGeneration !== null && previousGeneration !== msg.workerGeneration))
        ) {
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
        const requestId = extractRequestId(msg.args);
        const versionErr = checkPeerVersions(
          msg.rpcVersion,
          msg.contractSchemaVersion,
          "follower",
          requestId,
        );
        if (versionErr) {
          this.postBroadcast({
            kind: "rpc-res",
            to: msg.from,
            reqId: msg.reqId,
            rpcVersion: RPC_PROTOCOL_VERSION,
            contractSchemaVersion: HOST_CONTRACT_SCHEMA_VERSION,
            ok: false,
            error: versionErr.toPayload(),
          });
          return;
        }
        void this.proxyFollowerRequest(
          msg.from,
          msg.reqId,
          msg.method,
          msg.args,
          msg.workerGeneration,
        );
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
          if (pending.method === "resolve") {
            this.recordResolutionHandle(
              msg.value,
              msg.workerGeneration ?? this.activeWorkerGeneration,
            );
          }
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
    expectedWorkerGeneration?: string,
  ): Promise<void> {
    try {
      await this.ensureWorker();
      const generationAtDispatch = this.activeWorkerGeneration;
      if (
        HANDLE_DEPENDENT_METHODS.has(method) &&
        (expectedWorkerGeneration === undefined || expectedWorkerGeneration !== generationAtDispatch)
      ) {
        const requestId = extractRequestId(args);
        throw new TachibanaError(
          "ForeignResolution",
          `Resolution handle belongs to worker generation "${expectedWorkerGeneration ?? "unknown"}", not active generation "${generationAtDispatch ?? "none"}"`,
          requestId !== undefined ? { requestId } : undefined,
        );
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
      this.postBroadcast({
        kind: "rpc-res",
        to: fromTabId,
        reqId,
        rpcVersion: RPC_PROTOCOL_VERSION,
        contractSchemaVersion: HOST_CONTRACT_SCHEMA_VERSION,
        workerGeneration: generationAtDispatch ?? undefined,
        ok: true,
        value,
      });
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
        rpcVersion: RPC_PROTOCOL_VERSION,
        contractSchemaVersion: HOST_CONTRACT_SCHEMA_VERSION,
        ok: false,
        error: TachibanaError.fromUnknown(err).toPayload(),
      });
    }
  }

  /**
   * Replays idempotent reads after a leader or worker-generation change, rejects handle-dependent
   * calls with `ForeignResolution` (never replaying them against a replacement owner), and fails
   * non-idempotent writes with `LeaderDisconnected`.
   */
  private handleFailoverPendingCalls(): void {
    const entries = [...this.followerPending.entries()];
    this.followerPending.clear();

    for (const [, pending] of entries) {
      if (HANDLE_DEPENDENT_METHODS.has(pending.method)) {
        const requestId = extractRequestId(pending.args);
        pending.reject(
          new TachibanaError(
            "ForeignResolution",
            `Worker owner changed while "${pending.method}" was in progress; handle belongs to the previous worker generation`,
            requestId !== undefined ? { requestId } : undefined,
          ),
        );
        continue;
      }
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
      await this.ensureWorker();
      this.validateHandleForDispatch(method, args);
      const generationAtDispatch = this.activeWorkerGeneration;
      const value = await this.sendToWorker(
        { kind: "rpc", id: this.allocId(), method, args },
        onProgress,
      );
      if (method === "resolve") {
        this.recordResolutionHandle(value, generationAtDispatch);
      }
      const changeReason = MUTATION_CHANGE_REASON[method];
      if (changeReason) {
        if (this.role === "leader") {
          this.postBroadcast({ kind: "changed", from: this.tabId, reason: changeReason });
        }
        this.emitChange(changeReason, this.tabId);
      }
      return value as T;
    }

    if (this.leaderIncompatibleError) {
      throw this.leaderIncompatibleError;
    }
    const expectedWorkerGeneration = this.validateHandleForDispatch(method, args);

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
        rpcVersion: RPC_PROTOCOL_VERSION,
        contractSchemaVersion: HOST_CONTRACT_SCHEMA_VERSION,
        workerGeneration: expectedWorkerGeneration,
        method,
        args: preparedArgs,
      });
      this.startLeaderCheck();
    });
  }

  /**
   * Aborts a blocking import by terminating the Dedicated Worker, restarting it cleanly with a
   * fresh worker generation, and letting `HostCatalog::open_store` reclaim partial snapshots.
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
    this.activeWorkerGeneration = null;
    for (const pending of this.localPending.values()) {
      if (HANDLE_DEPENDENT_METHODS.has(pending.method)) {
        const requestId = extractRequestId(pending.args);
        pending.reject(
          new TachibanaError(
            "ForeignResolution",
            `Worker restarted while "${pending.method}" was in progress`,
            requestId !== undefined ? { requestId } : undefined,
          ),
        );
      } else {
        pending.reject(new TachibanaError("Cancelled", "Import cancelled by worker reset"));
      }
    }
    this.localPending.clear();
    this.workerReady = this.spawnAndInitWorker();
    await this.workerReady;
    if (this.role === "leader") {
      this.announceLeaderReady();
    }
  }

  /** Cleanly pauses OPFS handles, terminates any local Worker, and releases cross-tab locks. */
  async close(): Promise<void> {
    if (this.role === "closed") return;
    const prevRole = this.role;
    this.role = "closed";

    this.stopLeaderCheck();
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

    this.activeWorkerGeneration = null;
    const closedErr = new TachibanaError("WorkerClosed", "Tachibana client closed");
    this.rejectLeaderWaiters(closedErr);
    this.rejectAllLocalPending(closedErr);
    this.rejectAllFollowerPending(closedErr);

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
