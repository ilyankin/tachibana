import type { SerializedTachibanaError } from "./error.js";

/** Storage mode for the SQLite dictionary installation and optional Sudachi cache. */
export type StorageMode = "opfs" | "memory";

/** Reason emitted on cross-tab `onChange` notifications after a mutating operation succeeds. */
export type ChangeReason =
  | "install"
  | "delete"
  | "rename"
  | "setEnabled"
  | "setOrder"
  | "collectGarbage"
  | "configure"
  | "sudachi";

/** Event delivered to `client.onChange(...)` listeners across all open tabs. */
export interface ChangeEvent {
  readonly reason: ChangeReason;
  readonly sourceTabId: string;
}

/** Progress event emitted while downloading, caching, or loading a Sudachi `system.dic`. */
export interface SudachiProgress {
  readonly phase: "downloading" | "writing" | "loading" | "done";
  readonly loadedBytes: number;
  readonly totalBytes: number;
}

/** RPC method names supported by the dedicated Worker. */
export type RpcMethod =
  | "install"
  | "list"
  | "delete"
  | "rename"
  | "setEnabled"
  | "setOrder"
  | "collectGarbage"
  | "configure"
  | "verifyIntegrity"
  | "status"
  | "metadata"
  | "lookupExact"
  | "lookupAt"
  | "lookupJapanese"
  | "lookupJapaneseAt"
  | "lookupReader"
  | "lookupReaderCards"
  | "analyzeText"
  | "resolveFormOf"
  | "loadArticle"
  | "articles"
  | "loadResource"
  | "termMeta"
  | "tags"
  | "installSudachi"
  | "loadCachedSudachi"
  | "unloadSudachi"
  | "deleteSudachi"
  | "hasCachedSudachi"
  | "pauseStorage";

/** Idempotent read methods that can be retried transparently if the leader tab disconnects. */
export const IDEMPOTENT_READ_METHODS: ReadonlySet<RpcMethod> = new Set<RpcMethod>([
  "list",
  "verifyIntegrity",
  "status",
  "metadata",
  "lookupExact",
  "lookupAt",
  "lookupJapanese",
  "lookupJapaneseAt",
  "lookupReader",
  "lookupReaderCards",
  "analyzeText",
  "resolveFormOf",
  "loadArticle",
  "articles",
  "loadResource",
  "termMeta",
  "tags",
  "hasCachedSudachi",
]);

/** Maps mutating RPC methods to the cross-tab `ChangeReason` broadcast on success. */
export const MUTATION_CHANGE_REASON: Partial<Record<RpcMethod, ChangeReason>> = {
  install: "install",
  delete: "delete",
  rename: "rename",
  setEnabled: "setEnabled",
  setOrder: "setOrder",
  collectGarbage: "collectGarbage",
  configure: "configure",
  installSudachi: "sudachi",
  loadCachedSudachi: "sudachi",
  unloadSudachi: "sudachi",
  deleteSudachi: "sudachi",
};

/** Configuration sent once to initialize the Dedicated Worker. */
export interface WorkerInitConfig {
  readonly storage: StorageMode;
  readonly directory: string;
  readonly initialCapacity?: number;
  readonly wasmUrl?: string;
  readonly autoLoadSudachi?: boolean;
}

/** Messages sent from the client (leader tab) to the Dedicated Worker. */
export type WorkerInboundMessage =
  | { readonly kind: "init"; readonly id: string; readonly config: WorkerInitConfig }
  | { readonly kind: "rpc"; readonly id: string; readonly method: RpcMethod; readonly args: unknown[] };

/** Messages sent from the Dedicated Worker back to the leader tab. */
export type WorkerOutboundMessage =
  | { readonly kind: "res"; readonly id: string; readonly ok: true; readonly value: unknown }
  | {
      readonly kind: "res";
      readonly id: string;
      readonly ok: false;
      readonly error: SerializedTachibanaError;
    }
  | { readonly kind: "progress"; readonly id: string; readonly progress: unknown };

/** Messages exchanged between tabs over `BroadcastChannel`. */
export type BroadcastMessage =
  | { readonly kind: "ping"; readonly from: string }
  | { readonly kind: "leader-ready"; readonly leaderId: string }
  | {
      readonly kind: "rpc-req";
      readonly from: string;
      readonly reqId: string;
      readonly method: RpcMethod;
      readonly args: unknown[];
    }
  | {
      readonly kind: "rpc-res";
      readonly to: string;
      readonly reqId: string;
      readonly ok: true;
      readonly value: unknown;
    }
  | {
      readonly kind: "rpc-res";
      readonly to: string;
      readonly reqId: string;
      readonly ok: false;
      readonly error: SerializedTachibanaError;
    }
  | {
      readonly kind: "rpc-progress";
      readonly to: string;
      readonly reqId: string;
      readonly progress: unknown;
    }
  | { readonly kind: "changed"; readonly from: string; readonly reason: ChangeReason };
