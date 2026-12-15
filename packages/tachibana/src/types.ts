export type {
  AnalyzeTextRequest,
  AnalyzeTextResponse,
  Article,
  ArticleRequest,
  ArticleResponse,
  ArticlesRequest,
  ArticlesResponse,
  ContextFallback,
  ContextMode,
  ContextPolicies,
  ContextPromotion,
  ContextRanking,
  ContractError,
  ContractErrorCode,
  CoordinateUnit,
  DeinflectionStep,
  DictionaryInfo,
  DictionaryKind,
  DictionaryMetadata,
  DictionarySection,
  DualOffset,
  DualSpan,
  EntryRef,
  ExactLookupRequest,
  ExactLookupResponse,
  FormOfLimit,
  FormOfLink,
  FormOfOptions,
  FormOfOutcome,
  FormOfPath,
  FormOfRequest,
  FormOfResponse,
  FormOfStep,
  Frequency,
  FrequencyMode,
  GlossaryItem,
  HostEngineOptions,
  HostFrequency,
  ImportPhase,
  ImportProgress,
  ImportRequest,
  Inflection,
  InflectionClass,
  InstallConflict,
  InstalledDictionary,
  Ipa,
  JapaneseLookupAtRequest,
  JapaneseLookupAtResponse,
  JapaneseLookupHit,
  JapaneseLookupLimit,
  JapaneseLookupOptions,
  JapaneseLookupRequest,
  JapaneseLookupResponse,
  JapaneseLookupStats,
  JapaneseRanking,
  LoadedWord,
  LoadSelectedRequest,
  LoadSelectedResponse,
  LookupAtHit,
  LookupAtLimit,
  LookupAtOptions,
  LookupAtRequest,
  LookupAtResponse,
  LookupDecision,
  LookupHit,
  LookupWordsResponse,
  MatchKind,
  MetadataRequest,
  MetadataResponse,
  MetaSource,
  MorphologyGroups,
  NormalizationOptions,
  NormalizationRule,
  NormalizationStep,
  Pitch,
  PitchAccent,
  ResolutionId,
  ResolveRequest,
  ResolveResponse,
  ResourceRequest,
  Ruby,
  SelectedWord,
  SelectedWordId,
  SourceLocation,
  Span,
  Tag,
  TagsRequest,
  TagsResponse,
  TermKey,
  TermMeta,
  TermMetaRequest,
  TermMetaResponse,
  TokenInfo,
  TransformationRanking,
  WasmStatus,
  WordDetails,
} from "../wasm/tachibana_wasm.js";

export type { TachibanaErrorCode, SerializedTachibanaError } from "./error.js";
export type { ChangeEvent, ChangeReason, StorageMode, SudachiProgress } from "./protocol.js";
export type { SudachiInstallOptions, SudachiSource } from "./sudachi-opfs.js";

import type {
  ContextMode,
  CoordinateUnit,
  EntryRef,
  FormOfOptions,
  ImportProgress,
  JapaneseLookupOptions,
  LookupAtOptions,
  ResolutionId,
  Ruby,
  SelectedWordId,
  TermKey,
} from "../wasm/tachibana_wasm.js";
import type { StorageMode } from "./protocol.js";

/** Supported input sources for Yomitan dictionary or frequency ZIP archives. */
export type DictionarySource = Blob | Uint8Array | ArrayBuffer;

/** Options for opening a {@link Tachibana} browser client. */
export interface OpenOptions {
  /**
   * Storage backend:
   * - `"opfs"` (default): persistent SQLite installation in Origin Private File System (`opfs-sahpool`)
   *   with transparent multi-tab coordination via Web Locks + `BroadcastChannel`.
   * - `"memory"`: ephemeral in-memory SQLite installation (works without OPFS or HTTPS).
   */
  storage?: StorageMode;
  /** OPFS directory name isolating this installation (default `"tachibana"`). */
  directory?: string;
  /** Initial number of OPFS sync access handle slots allocated on first run (default `16`). */
  initialCapacity?: number;
  /**
   * When `true` in OPFS mode, automatically loads a previously cached Sudachi `system.dic`
   * during `open()` if present in OPFS (default `false` so startup stays instant).
   */
  autoLoadSudachi?: boolean;
  /** Optional override URL for the dedicated Web Worker script (useful for custom CSP/bundlers). */
  workerUrl?: string | URL;
  /** Optional override URL for the `.wasm` binary (useful for CDN/CSP hosting). */
  wasmUrl?: string | URL;
}

/** Options for installing a Yomitan dictionary or frequency archive. */
export interface InstallOptions {
  /** Existing dictionary ID to replace in-place; omit to install as a new dictionary. */
  replace?: string;
  /** Throttled progress updates emitted while reading and indexing the archive. */
  onProgress?: (progress: ImportProgress) => void;
}

/** Ergonomic input for `resolve` and `lookupWords` (`unit` defaults to `"Utf16CodeUnits"`). */
export interface ResolveInput {
  text: string;
  position: number;
  unit?: CoordinateUnit;
  context?: ContextMode;
  maxWords?: number;
  ruby?: Ruby[];
  requestId?: bigint;
}

/** Ergonomic input for `loadSelected`. */
export interface LoadSelectedInput {
  resolutionId: ResolutionId;
  wordIds: SelectedWordId[];
  requestId?: bigint;
}

/** Ergonomic input for `lookupExact`. */
export interface ExactLookupInput {
  query: string;
  limit?: number;
  requestId?: bigint;
}

/** Ergonomic input for `lookupAt` (`unit` defaults to `"Utf16CodeUnits"`). */
export interface LookupAtInput {
  text: string;
  position: number;
  unit?: CoordinateUnit;
  options?: LookupAtOptions;
  requestId?: bigint;
}

/** Ergonomic input for `lookupJapanese`. */
export interface JapaneseLookupInput {
  query: string;
  options: JapaneseLookupOptions;
  requestId?: bigint;
}

/** Ergonomic input for `lookupJapaneseAt` (`unit` defaults to `"Utf16CodeUnits"`). */
export interface JapaneseLookupAtInput {
  text: string;
  position: number;
  unit?: CoordinateUnit;
  options: JapaneseLookupOptions;
  requestId?: bigint;
}

/** Ergonomic input for `analyzeText`. */
export interface AnalyzeTextInput {
  text: string;
  requestId?: bigint;
}

/** Ergonomic input for `resolveFormOf`. */
export interface FormOfInput {
  entry: EntryRef;
  options?: FormOfOptions;
  requestId?: bigint;
}

/** Ergonomic input for `termMeta`. */
export interface TermMetaInput {
  keys: TermKey[];
  requestId?: bigint;
}
