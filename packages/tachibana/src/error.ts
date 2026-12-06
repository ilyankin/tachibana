import type { ContractError, ContractErrorCode, InstallConflict } from "../wasm/tachibana_wasm.js";

/** Error codes emitted by the Rust host contract plus browser/coordinator lifecycle codes. */
export type TachibanaErrorCode =
  | ContractErrorCode
  | "OpfsUnavailable"
  | "LeaderDisconnected"
  | "WorkerClosed"
  | "DownloadFailed";

/** Structured error payload safe for `postMessage` and `BroadcastChannel` cloning. */
export interface SerializedTachibanaError {
  readonly code: TachibanaErrorCode;
  readonly message: string;
  readonly request_id?: bigint;
  readonly conflict?: InstallConflict;
}

/**
 * Error thrown by `@ilyankin/tachibana` methods.
 *
 * Preserves the engine's machine-readable `code`, optional `requestId`, and `conflict` details
 * (for example, `AlreadyInstalled` returns the conflicting dictionary metadata in `conflict`).
 */
export class TachibanaError extends Error {
  readonly code: TachibanaErrorCode;
  readonly requestId?: bigint;
  readonly conflict?: InstallConflict;

  constructor(
    code: TachibanaErrorCode,
    message: string,
    options?: { requestId?: bigint; conflict?: InstallConflict },
  ) {
    super(message);
    this.name = "TachibanaError";
    this.code = code;
    this.requestId = options?.requestId;
    this.conflict = options?.conflict;
  }

  /** Serializes this error for cross-worker / cross-tab transport. */
  toPayload(): SerializedTachibanaError {
    const payload: {
      code: TachibanaErrorCode;
      message: string;
      request_id?: bigint;
      conflict?: InstallConflict;
    } = {
      code: this.code,
      message: this.message,
    };
    if (this.requestId !== undefined) {
      payload.request_id = this.requestId;
    }
    if (this.conflict !== undefined) {
      payload.conflict = this.conflict;
    }
    return payload;
  }

  /** Reconstructs a `TachibanaError` from a WASM `ContractError` or serialized RPC error. */
  static fromUnknown(err: unknown, fallbackCode: TachibanaErrorCode = "Storage"): TachibanaError {
    if (err instanceof TachibanaError) {
      return err;
    }
    if (isSerializedError(err)) {
      return new TachibanaError(err.code, err.message, {
        requestId: err.request_id,
        conflict: err.conflict,
      });
    }
    if (err instanceof Error) {
      return new TachibanaError(fallbackCode, err.message);
    }
    return new TachibanaError(fallbackCode, String(err));
  }
}

export function isSerializedError(
  value: unknown,
): value is SerializedTachibanaError | ContractError {
  return (
    typeof value === "object" &&
    value !== null &&
    "code" in value &&
    typeof (value as { code: unknown }).code === "string" &&
    "message" in value &&
    typeof (value as { message: unknown }).message === "string"
  );
}
