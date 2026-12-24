/// <reference lib="webworker" />
/**
 * Extra Web Workers for the import of large archives. Each runs the package's own worker script with another instance
 * of the WebAssembly module and turns term banks into rows; the dedicated worker reads the archive and writes to
 * SQLite. They exchange messages only, so the page needs no COOP or COEP headers.
 */

import initWasm, {
  compiled_module,
  ImportBankPreparer,
  type ImportWorkers,
} from "../wasm/tachibana_wasm.js";

/** With more of them, a Kolobok import in Chromium was no faster: the dedicated worker is busy with SQLite. */
const MAX_WORKERS = 2;

/** First message to an import worker. */
export interface ImportWorkerInit {
  readonly kind: "importWorker";
  readonly module: WebAssembly.Module;
  readonly dictionary: Uint8Array;
}

interface BankRequest {
  readonly bank: bigint;
  readonly maxRowBytes: number;
  readonly json: Uint8Array;
}

/** Rows of the oldest unanswered bank; `undefined` leaves the bank to the dedicated worker. */
type BankReply = Uint8Array | undefined;

class ImportWorker {
  private readonly worker: Worker;
  private readonly waiting: Array<(reply: BankReply) => void> = [];
  private failed = false;

  constructor(init: ImportWorkerInit) {
    // The script that already runs here: bundlers have resolved its URL, and it answers to `importWorker` too.
    this.worker = new Worker(self.location.href, { type: "module" });
    this.worker.onmessage = (event: MessageEvent<BankReply>) => this.waiting.shift()?.(event.data);
    this.worker.onerror = (event) => {
      event.preventDefault();
      this.close();
    };
    this.worker.onmessageerror = () => this.close();
    this.worker.postMessage(init);
  }

  get load(): number {
    return this.failed ? Number.POSITIVE_INFINITY : this.waiting.length;
  }

  prepare(request: BankRequest): Promise<BankReply> {
    if (this.failed) return Promise.resolve(undefined);
    return new Promise((resolve) => {
      this.waiting.push(resolve);
      this.worker.postMessage(request, [request.json.buffer as ArrayBuffer]);
    });
  }

  close(): void {
    this.failed = true;
    this.worker.terminate();
    for (const resolve of this.waiting.splice(0)) resolve(undefined);
  }
}

/** The import workers of one installation. They start when the engine finds the archive large enough. */
export class ImportWorkerPool implements ImportWorkers {
  private workers: ImportWorker[] = [];

  start(dictionary: Uint8Array): number {
    const count = Math.min(MAX_WORKERS, (navigator.hardwareConcurrency || 1) - 1);
    try {
      const init: ImportWorkerInit = { kind: "importWorker", module: compiled_module(), dictionary };
      while (this.workers.length < count) this.workers.push(new ImportWorker(init));
    } catch {
      // No nested workers, or a policy against them. Those that did start are enough.
    }
    return this.workers.length * 2;
  }

  prepare(bank: bigint, maxRowBytes: number, json: Uint8Array): Promise<BankReply> {
    const worker = this.workers.reduce((best, next) => (next.load < best.load ? next : best));
    return worker.prepare({ bank, maxRowBytes, json });
  }

  close(): void {
    for (const worker of this.workers) worker.close();
    this.workers = [];
  }
}

/** Turns this worker into an import worker for the rest of its life. */
export function serveImport(init: ImportWorkerInit): void {
  const ready = initWasm({ module_or_path: init.module }).then(
    () => new ImportBankPreparer(init.dictionary),
  );
  // Reported per bank below.
  ready.catch(() => {});
  let queue: Promise<void> = Promise.resolve();
  self.onmessage = (event: MessageEvent<BankRequest>) => {
    const { bank, maxRowBytes, json } = event.data;
    queue = queue.then(async () => {
      let rows: BankReply;
      try {
        rows = (await ready).prepare(bank, maxRowBytes, json);
      } catch {
        rows = undefined;
      }
      if (rows) self.postMessage(rows, [rows.buffer as ArrayBuffer]);
      else self.postMessage(undefined);
    });
  };
}
