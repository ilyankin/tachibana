import { Coordinator } from "./coordinator.js";
import type {
  AnalyzeTextInput,
  AnalyzeTextResponse,
  ArticleResponse,
  ArticlesResponse,
  ChangeEvent,
  DictionarySource,
  EntryRef,
  ExactLookupInput,
  ExactLookupResponse,
  FormOfInput,
  FormOfResponse,
  HostEngineOptions,
  ImportProgress,
  ImportRequest,
  InstalledDictionary,
  InstallOptions,
  JapaneseLookupAtInput,
  JapaneseLookupAtResponse,
  JapaneseLookupInput,
  JapaneseLookupResponse,
  LookupAtInput,
  LookupAtResponse,
  MetadataResponse,
  OpenOptions,
  ReaderCardsResponse,
  ReaderLookupResponse,
  ReaderTapInput,
  SudachiInstallOptions,
  SudachiProgress,
  SudachiSource,
  TagsResponse,
  TermMetaInput,
  TermMetaResponse,
  WasmStatus,
} from "./types.js";

/**
 * Browser client for the Tachibana offline Japanese dictionary engine.
 *
 * Runs SQLite + WebAssembly inside a Dedicated Web Worker (persisting dictionaries in OPFS via
 * `opfs-sahpool` without requiring COOP/COEP headers) and coordinates multiple open tabs
 * transparently through Web Locks + `BroadcastChannel`.
 */
export class Tachibana {
  private readonly coordinator: Coordinator;
  private nextRequestId = 1n;

  private constructor(coordinator: Coordinator) {
    this.coordinator = coordinator;
  }

  /**
   * Opens a Tachibana dictionary installation in the browser.
   *
   * Defaults to persistent OPFS storage (`directory: "tachibana"`) with automatic multi-tab
   * coordination. Pass `{ storage: "memory" }` for ephemeral sessions (tests, incognito, HTTP).
   */
  static async open(options: OpenOptions = {}): Promise<Tachibana> {
    const coordinator = await Coordinator.open({
      storage: options.storage ?? "opfs",
      directory: options.directory ?? "tachibana",
      initialCapacity: options.initialCapacity,
      autoLoadSudachi: options.autoLoadSudachi,
      workerUrl: options.workerUrl,
      wasmUrl: options.wasmUrl,
    });
    return new Tachibana(coordinator);
  }

  /** Whether this tab currently owns the Dedicated Worker (`true` in memory mode or leader tab). */
  get isLeader(): boolean {
    return this.coordinator.isLeader;
  }

  /** Unique identifier of this tab instance (matches `ChangeEvent.sourceTabId`). */
  get tabId(): string {
    return this.coordinator.tabId;
  }

  /** Subscribes to dictionary/configuration/Sudachi mutations across all open tabs. */
  onChange(listener: (event: ChangeEvent) => void): () => void {
    return this.coordinator.onChange(listener);
  }

  private allocRequestId(explicit?: bigint): bigint {
    if (explicit !== undefined) return explicit;
    const id = this.nextRequestId;
    this.nextRequestId += 1n;
    return id;
  }

  // ---------------------------------------------------------------------------
  // Installation management
  // ---------------------------------------------------------------------------

  /** Installs a Yomitan dictionary or frequency ZIP archive and returns its catalog summary. */
  async install(
    source: DictionarySource,
    options: InstallOptions = {},
  ): Promise<InstalledDictionary> {
    const request: ImportRequest | undefined =
      options.replace !== undefined ? { replace: options.replace } : undefined;
    const onProgress = options.onProgress
      ? (p: unknown) => options.onProgress?.(p as ImportProgress)
      : undefined;
    return await this.coordinator.call<InstalledDictionary>("install", [source, request], onProgress);
  }

  /**
   * Aborts an in-flight import on the leader tab by terminating and restarting the Worker,
   * then automatically reclaiming any partial snapshot files.
   */
  async cancelImport(): Promise<void> {
    await this.coordinator.restartWorker();
  }

  /** Lists all installed dictionaries in lookup priority order. */
  async list(): Promise<InstalledDictionary[]> {
    return await this.coordinator.call<InstalledDictionary[]>("list");
  }

  /** Deletes dictionary `dictionaryId` and immediately reclaims its OPFS snapshot file. */
  async delete(dictionaryId: string): Promise<void> {
    await this.coordinator.call<void>("delete", [dictionaryId]);
  }

  /** Sets or clears (`null`/`undefined`) the user-visible display title for `dictionaryId`. */
  async rename(dictionaryId: string, title?: string | null): Promise<void> {
    await this.coordinator.call<void>("rename", [dictionaryId, title ?? undefined]);
  }

  /** Enables or disables `dictionaryId` for subsequent lookups. */
  async setEnabled(dictionaryId: string, enabled: boolean): Promise<void> {
    await this.coordinator.call<void>("setEnabled", [dictionaryId, enabled]);
  }

  /** Sets the dictionary lookup priority order; `ids` must include every installed ID once. */
  async setOrder(ids: string[]): Promise<void> {
    await this.coordinator.call<void>("setOrder", [ids]);
  }

  /** Removes unreferenced snapshots and leftovers from interrupted imports. */
  async collectGarbage(): Promise<void> {
    await this.coordinator.call<void>("collectGarbage");
  }

  /** Updates engine configuration (for example, enabling installed frequency ranking). */
  async configure(options: HostEngineOptions): Promise<void> {
    await this.coordinator.call<void>("configure", [options]);
  }

  /** Verifies SQLite integrity of the catalog and all active snapshots; returns verified count. */
  async verifyIntegrity(): Promise<bigint> {
    return await this.coordinator.call<bigint>("verifyIntegrity");
  }

  /** Returns current storage, dictionary count, frequency, pool capacity, and Sudachi state. */
  async status(): Promise<WasmStatus> {
    return await this.coordinator.call<WasmStatus>("status");
  }

  // ---------------------------------------------------------------------------
  // Lookup & reading
  // ---------------------------------------------------------------------------

  /**
   * Looks up a reader tap and returns ready-to-render cards with articles, tags, frequency,
   * pitch accents, IPA, and optional Sudachi context analysis.
   *
   * `position` defaults to UTF-16 code units (matching JS `string` indices and DOM ranges).
   */
  async lookupReaderCards(input: ReaderTapInput): Promise<ReaderCardsResponse> {
    return await this.coordinator.call<ReaderCardsResponse>("lookupReaderCards", [
      {
        request_id: this.allocRequestId(input.request_id),
        text: input.text,
        position: input.position,
        unit: input.unit ?? "Utf16CodeUnits",
        ruby: input.ruby ?? [],
        options: input.options,
      },
    ]);
  }

  /** Phase-1 reader tap lookup returning grouped headwords and highlight span without article bodies. */
  async lookupReader(input: ReaderTapInput): Promise<ReaderLookupResponse> {
    return await this.coordinator.call<ReaderLookupResponse>("lookupReader", [
      {
        request_id: this.allocRequestId(input.request_id),
        text: input.text,
        position: input.position,
        unit: input.unit ?? "Utf16CodeUnits",
        ruby: input.ruby ?? [],
        options: input.options,
      },
    ]);
  }

  /** Exact term or reading lookup. */
  async lookupExact(input: ExactLookupInput): Promise<ExactLookupResponse> {
    return await this.coordinator.call<ExactLookupResponse>("lookupExact", [
      {
        request_id: this.allocRequestId(input.request_id),
        query: input.query,
        limit: input.limit ?? 20,
      },
    ]);
  }

  /** Direct prefix scan at `input.position` without morphological deinflection. */
  async lookupAt(input: LookupAtInput): Promise<LookupAtResponse> {
    return await this.coordinator.call<LookupAtResponse>("lookupAt", [
      {
        request_id: this.allocRequestId(input.request_id),
        text: input.text,
        position: input.position,
        unit: input.unit ?? "Utf16CodeUnits",
        options: input.options,
      },
    ]);
  }

  /** Whole-query Japanese normalization and deinflection lookup. */
  async lookupJapanese(input: JapaneseLookupInput): Promise<JapaneseLookupResponse> {
    return await this.coordinator.call<JapaneseLookupResponse>("lookupJapanese", [
      {
        request_id: this.allocRequestId(input.request_id),
        query: input.query,
        options: input.options,
      },
    ]);
  }

  /** Position-based Japanese normalization, deinflection, and optional context lookup. */
  async lookupJapaneseAt(input: JapaneseLookupAtInput): Promise<JapaneseLookupAtResponse> {
    return await this.coordinator.call<JapaneseLookupAtResponse>("lookupJapaneseAt", [
      {
        request_id: this.allocRequestId(input.request_id),
        text: input.text,
        position: input.position,
        unit: input.unit ?? "Utf16CodeUnits",
        options: input.options,
      },
    ]);
  }

  /** Tokenizes `input.text` with readings and spans using the loaded Sudachi analyzer. */
  async analyzeText(input: AnalyzeTextInput): Promise<AnalyzeTextResponse> {
    return await this.coordinator.call<AnalyzeTextResponse>("analyzeText", [
      {
        request_id: this.allocRequestId(input.request_id),
        text: input.text,
      },
    ]);
  }

  /** Traverses outgoing `FormOf` links from `input.entry`. */
  async resolveFormOf(input: FormOfInput): Promise<FormOfResponse> {
    return await this.coordinator.call<FormOfResponse>("resolveFormOf", [
      {
        request_id: this.allocRequestId(input.request_id),
        entry: input.entry,
        options: input.options,
      },
    ]);
  }

  /** Loads the article body for a single `EntryRef`. */
  async loadArticle(entry: EntryRef, requestId?: bigint): Promise<ArticleResponse> {
    return await this.coordinator.call<ArticleResponse>("loadArticle", [
      { request_id: this.allocRequestId(requestId), entry },
    ]);
  }

  /** Loads multiple article bodies in one batch call. */
  async loadArticles(entries: EntryRef[], requestId?: bigint): Promise<ArticlesResponse> {
    return await this.coordinator.call<ArticlesResponse>("articles", [
      { request_id: this.allocRequestId(requestId), entries },
    ]);
  }

  /** Loads raw bytes for a dictionary resource file (`styles.css`, images, etc.) or `null` if absent. */
  async loadResource(
    snapshotId: string,
    path: string,
    requestId?: bigint,
  ): Promise<Uint8Array | null> {
    return await this.coordinator.call<Uint8Array | null>("loadResource", [
      { request_id: this.allocRequestId(requestId), snapshot_id: snapshotId, path },
    ]);
  }

  /** Reads `index.json` metadata of a pinned snapshot. */
  async metadata(snapshotId: string, requestId?: bigint): Promise<MetadataResponse> {
    return await this.coordinator.call<MetadataResponse>("metadata", [
      { request_id: this.allocRequestId(requestId), snapshot_id: snapshotId },
    ]);
  }

  /** Fetches aggregated frequency, pitch, and IPA metadata for the requested `(term, reading)` keys. */
  async termMeta(input: TermMetaInput): Promise<TermMetaResponse> {
    return await this.coordinator.call<TermMetaResponse>("termMeta", [
      { request_id: this.allocRequestId(input.request_id), keys: input.keys },
    ]);
  }

  /** Reads the tag bank definitions of a pinned snapshot. */
  async tags(snapshotId: string, requestId?: bigint): Promise<TagsResponse> {
    return await this.coordinator.call<TagsResponse>("tags", [
      { request_id: this.allocRequestId(requestId), snapshot_id: snapshotId },
    ]);
  }

  // ---------------------------------------------------------------------------
  // Sudachi morphological analyzer (optional, progressive enhancement)
  // ---------------------------------------------------------------------------

  /**
   * Downloads or reads a Sudachi `system.dic` (optionally `.gz`), caches it in OPFS (in OPFS mode),
   * and streams it into WASM in 2 MiB chunks to minimize peak RAM usage.
   */
  async installSudachi(
    source: SudachiSource,
    options: SudachiInstallOptions = {},
  ): Promise<WasmStatus> {
    const { onProgress, ...serializableOpts } = options;
    const forwardProgress = onProgress
      ? (p: unknown) => onProgress(p as SudachiProgress)
      : undefined;
    return await this.coordinator.call<WasmStatus>(
      "installSudachi",
      [source, serializableOpts],
      forwardProgress,
    );
  }

  /** Loads a previously cached Sudachi `system.dic` directly from OPFS without network traffic. */
  async loadCachedSudachi(options?: {
    onProgress?: (progress: SudachiProgress) => void;
  }): Promise<WasmStatus> {
    const forwardProgress = options?.onProgress
      ? (p: unknown) => options.onProgress?.(p as SudachiProgress)
      : undefined;
    return await this.coordinator.call<WasmStatus>("loadCachedSudachi", [], forwardProgress);
  }

  /** Unloads the Sudachi analyzer from WASM memory while keeping any OPFS cached file intact. */
  async unloadSudachi(): Promise<void> {
    await this.coordinator.call<void>("unloadSudachi");
  }

  /** Unloads Sudachi from memory and deletes the cached `system.dic` from OPFS. */
  async deleteSudachi(): Promise<void> {
    await this.coordinator.call<void>("deleteSudachi");
  }

  /** Returns `true` when a complete cached `system.dic` is stored in OPFS. */
  async hasCachedSudachi(): Promise<boolean> {
    return await this.coordinator.call<boolean>("hasCachedSudachi");
  }

  /** Closes the client, releasing OPFS locks/handles and allowing standby tabs to take over. */
  async close(): Promise<void> {
    await this.coordinator.close();
  }
}
