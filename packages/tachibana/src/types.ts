export type {
  AnalyzeTextRequest,
  AnalyzeTextResponse,
  Article,
  ArticleRequest,
  ArticleResponse,
  ArticlesRequest,
  ArticlesResponse,
  ContextFallback,
  ContextPolicies,
  ContextPromotion,
  ContextRanking,
  ContractError,
  ContractErrorCode,
  CoordinateUnit,
  DeinflectionStep,
  DictionaryInfo,
  DictionaryKind,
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
  LookupAtHit,
  LookupAtLimit,
  LookupAtOptions,
  LookupAtRequest,
  LookupAtResponse,
  LookupHit,
  MatchKind,
  Metadata,
  MetadataRequest,
  MetadataResponse,
  MetaSource,
  MorphologyGroups,
  NormalizationOptions,
  NormalizationRule,
  NormalizationStep,
  Pitch,
  PitchAccent,
  ReaderCard,
  ReaderCardsResponse,
  ReaderLookupOptions,
  ReaderLookupProfile,
  ReaderLookupRequest,
  ReaderLookupResponse,
  ReaderSection,
  ReaderWord,
  ResourceRequest,
  Ruby,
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
} from "../wasm/tachibana_wasm.js";

export type { TachibanaErrorCode, SerializedTachibanaError } from "./error.js";
export type { ChangeEvent, ChangeReason, StorageMode, SudachiProgress } from "./protocol.js";
export type { SudachiInstallOptions, SudachiSource } from "./sudachi-opfs.js";

import type {
  CoordinateUnit,
  EntryRef,
  FormOfOptions,
  ImportProgress,
  JapaneseLookupOptions,
  LookupAtOptions,
  ReaderLookupOptions,
  Ruby,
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

/** Ergonomic input for `lookupReader` and `lookupReaderCards` (`unit` defaults to `"Utf16CodeUnits"`). */
export interface ReaderTapInput {
  text: string;
  position: number;
  unit?: CoordinateUnit;
  ruby?: Ruby[];
  options?: ReaderLookupOptions;
  request_id?: bigint;
}

/** Ergonomic input for `lookupExact`. */
export interface ExactLookupInput {
  query: string;
  limit?: number;
  request_id?: bigint;
}

/** Ergonomic input for `lookupAt` (`unit` defaults to `"Utf16CodeUnits"`). */
export interface LookupAtInput {
  text: string;
  position: number;
  unit?: CoordinateUnit;
  options?: LookupAtOptions;
  request_id?: bigint;
}

/** Ergonomic input for `lookupJapanese`. */
export interface JapaneseLookupInput {
  query: string;
  options: JapaneseLookupOptions;
  request_id?: bigint;
}

/** Ergonomic input for `lookupJapaneseAt` (`unit` defaults to `"Utf16CodeUnits"`). */
export interface JapaneseLookupAtInput {
  text: string;
  position: number;
  unit?: CoordinateUnit;
  options: JapaneseLookupOptions;
  request_id?: bigint;
}

/** Ergonomic input for `analyzeText`. */
export interface AnalyzeTextInput {
  text: string;
  request_id?: bigint;
}

/** Ergonomic input for `resolveFormOf`. */
export interface FormOfInput {
  entry: EntryRef;
  options?: FormOfOptions;
  request_id?: bigint;
}

/** Ergonomic input for `termMeta`. */
export interface TermMetaInput {
  keys: TermKey[];
  request_id?: bigint;
}
