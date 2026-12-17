package io.github.ilyankin.tachibana

import kotlin.concurrent.atomics.AtomicBoolean
import kotlin.concurrent.atomics.AtomicLong
import kotlin.concurrent.atomics.ExperimentalAtomicApi
import kotlinx.coroutines.CoroutineDispatcher
import uniffi.tachibana.AnalyzeTextRequest
import uniffi.tachibana.AnalyzeTextResponse
import uniffi.tachibana.ArticleRequest
import uniffi.tachibana.ArticleResponse
import uniffi.tachibana.ArticlesRequest
import uniffi.tachibana.ArticlesResponse
import uniffi.tachibana.ContextMode
import uniffi.tachibana.CoordinateUnit
import uniffi.tachibana.DictionaryInfo
import uniffi.tachibana.EntryRef
import uniffi.tachibana.ExactLookupRequest
import uniffi.tachibana.ExactLookupResponse
import uniffi.tachibana.FormOfOptions
import uniffi.tachibana.FormOfRequest
import uniffi.tachibana.FormOfResponse
import uniffi.tachibana.JapaneseLookupAtRequest
import uniffi.tachibana.JapaneseLookupAtResponse
import uniffi.tachibana.JapaneseLookupOptions
import uniffi.tachibana.JapaneseLookupRequest
import uniffi.tachibana.JapaneseLookupResponse
import uniffi.tachibana.LoadSelectedRequest
import uniffi.tachibana.LoadedWord
import uniffi.tachibana.LookupAtOptions
import uniffi.tachibana.LookupAtRequest
import uniffi.tachibana.LookupAtResponse
import uniffi.tachibana.LookupWordsResponse
import uniffi.tachibana.MetadataRequest
import uniffi.tachibana.MetadataResponse
import uniffi.tachibana.ResolutionId
import uniffi.tachibana.LookupDecision
import uniffi.tachibana.ResolveRequest
import uniffi.tachibana.ResolveResponse
import uniffi.tachibana.ResourceRequest
import uniffi.tachibana.ResourceResponse
import uniffi.tachibana.Ruby
import uniffi.tachibana.SelectedWord
import uniffi.tachibana.SelectedWordId
import uniffi.tachibana.TagsRequest
import uniffi.tachibana.TagsResponse
import uniffi.tachibana.TermKey
import uniffi.tachibana.TermMetaRequest
import uniffi.tachibana.TermMetaResponse
import uniffi.tachibana.WordDetails
import uniffi.tachibana_ffi.FfiCancellation
import uniffi.tachibana_ffi.FfiSession
import uniffi.tachibana_ffi.contractSchemaVersion

/** Shared settings for lazy and eager reader lookups. A null [maxWords] uses the engine default. */
public class ResolveOptions(
    public val maxWords: Int? = null,
    public val context: ContextMode? = null,
    public val ruby: List<Ruby> = emptyList(),
) {
    init {
        require(maxWords == null || maxWords > 0) { "maxWords must be positive" }
    }
}

internal val defaultOptions = ResolveOptions()

private fun Int.toPosition(): UInt {
    require(this >= 0) { "position must be non-negative" }
    return toUInt()
}

/**
 * Scoped handle to a lazy [TachibanaSession.resolve] decision.
 *
 * Always close via [use] (even when [words] is empty) to release the handle from the session's
 * 32-resolution registry and avoid `ContractErrorCode.RESOLUTION_CAPACITY`.
 */
@OptIn(ExperimentalAtomicApi::class)
public class ResolutionHandle internal constructor(
    private val response: ResolveResponse,
    private val session: TachibanaSession,
) : AutoCloseable {

    private val released = AtomicBoolean(false)

    private val resolutionId: ResolutionId get() = response.resolutionId
    public val requestId: ULong get() = response.requestId
    public val decision: LookupDecision get() = response.decision
    public val words: List<SelectedWord> get() = response.words

    /** Loads the first selected word, or returns null for an empty selection. */
    public suspend fun loadFirst(): WordDetails? = words.firstOrNull()?.let { load(it) }

    /** Loads one [word] from this selection. */
    public suspend fun load(word: SelectedWord): WordDetails =
        loadWords(listOf(word)).single().details

    /** Loads every selected word in display order. */
    public suspend fun loadAll(): List<LoadedWord> = loadWords(words)

    /** Loads a subset of [words] in original display order. */
    public suspend fun loadWords(words: List<SelectedWord>): List<LoadedWord> =
        session.loadSelected(resolutionId, words.map { it.id })

    /**
     * Releases the server-side resolution handle. Idempotent and safe inside `finally` blocks
     * without requiring a coroutine suspension point.
     */
    override fun close() {
        if (released.compareAndSet(expectedValue = false, newValue = true)) {
            session.releaseResolutionQuietly(resolutionId)
        }
    }
}

/**
 * Thread-safe lookup session over pinned dictionary snapshots.
 *
 * All suspending calls run on [dispatcher] (`Dispatchers.IO` by default) and automatically forward
 * Kotlin coroutine cancellation to Rust's cooperative cancellation token.
 */
@OptIn(ExperimentalAtomicApi::class)
public class TachibanaSession internal constructor(
    internal val ffi: FfiSession,
    private val nextRequestId: AtomicLong,
    private val dispatcher: CoroutineDispatcher,
) : AutoCloseable {

    private val schemaVersion: UInt = contractSchemaVersion()

    /** Pinned dictionary snapshots visible to this session in priority order. */
    public val dictionaries: List<DictionaryInfo> = ffi.dictionaries()

    /** Whether an enabled installed frequency dictionary is active in this session. */
    public val hasFrequencyDictionary: Boolean = ffi.hasFrequencyDictionary()

    /** Whether a context analyzer (such as Sudachi) is attached to this session. */
    public val hasContextAnalyzer: Boolean = ffi.hasContextAnalyzer()

    private fun allocateRequestId(): ULong = nextRequestId.fetchAndAdd(1L).toULong()

    // -------------------------------------------------------------------------
    // Contract v2 reader API
    // -------------------------------------------------------------------------

    private fun readerRequest(
        text: String,
        position: Int,
        options: ResolveOptions,
        unit: CoordinateUnit,
    ): ResolveRequest = ResolveRequest(
        schemaVersion = schemaVersion,
        requestId = allocateRequestId(),
        text = text,
        position = position.toPosition(),
        unit = unit,
        context = options.context,
        maxWords = options.maxWords?.toUInt(),
        ruby = options.ruby,
    )

    /** Runs [block] in the caller context and releases the selection even on cancellation. */
    public suspend fun <T> withResolution(
        text: String,
        position: Int,
        options: ResolveOptions = defaultOptions,
        unit: CoordinateUnit = CoordinateUnit.UTF16_CODE_UNITS,
        block: suspend (ResolutionHandle) -> T,
    ): T = resolve(text, position, options, unit).use { block(it) }

    /**
     * Resolves a tap without loading article bodies. [position] defaults to a Kotlin string index.
     * Prefer [withResolution] or close the returned handle with [use], even for empty selections.
     */
    public suspend fun resolve(
        text: String,
        position: Int,
        options: ResolveOptions = defaultOptions,
        unit: CoordinateUnit = CoordinateUnit.UTF16_CODE_UNITS,
    ): ResolutionHandle {
        val request = readerRequest(text, position, options, unit)
        val token = FfiCancellation()
        return try {
            acquireNative(dispatcher, onCancel = { token.cancel() }) {
                ResolutionHandle(ffi.resolve(request, token), this)
            }
        } finally {
            token.close()
        }
    }

    /** Loads definitions for [wordIds] belonging to [resolutionId] in display order. */
    internal suspend fun loadSelected(
        resolutionId: ResolutionId,
        wordIds: List<SelectedWordId>,
    ): List<LoadedWord> {
        val request = LoadSelectedRequest(
            schemaVersion = schemaVersion,
            requestId = allocateRequestId(),
            resolutionId = resolutionId,
            wordIds = wordIds,
        )
        val token = FfiCancellation()
        return try {
            runCancellable(dispatcher = dispatcher, onCancel = { token.cancel() }) {
                ffi.loadSelected(request, token).words
            }
        } finally {
            token.close()
        }
    }

    internal fun releaseResolutionQuietly(resolutionId: ResolutionId) {
        if (ffi.uniffiIsDestroyed) return
        try {
            ffi.releaseResolution(resolutionId)
        } catch (_: Throwable) {
            // Best-effort cleanup when closing a handle after session shutdown or prior release.
        }
    }

    /**
     * Resolves a tap position and eagerly loads all selected words in one call without retaining
     * a handle.
     */
    public suspend fun lookupWords(
        text: String,
        position: Int,
        options: ResolveOptions = defaultOptions,
        unit: CoordinateUnit = CoordinateUnit.UTF16_CODE_UNITS,
    ): LookupWordsResponse {
        val request = readerRequest(text, position, options, unit)
        val token = FfiCancellation()
        return try {
            runCancellable(dispatcher = dispatcher, onCancel = { token.cancel() }) {
                ffi.lookupWords(request, token)
            }
        } finally {
            token.close()
        }
    }

    // -------------------------------------------------------------------------
    // Analysis, metadata, resources, tags, term metadata
    // -------------------------------------------------------------------------

    /** Tokenizes [text] using the attached context analyzer; returns empty list without one. */
    public suspend fun analyzeText(text: String): AnalyzeTextResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.analyzeText(AnalyzeTextRequest(requestId = requestId, text = text))
        }
    }

    /** Reads the preserved `index.json` metadata of a pinned [snapshotId]. */
    public suspend fun metadata(snapshotId: String): MetadataResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.metadata(MetadataRequest(requestId = requestId, snapshotId = snapshotId))
        }
    }

    /** Loads raw bytes for a resource file (CSS, image, etc.) stored in [snapshotId]. */
    public suspend fun loadResource(snapshotId: String, path: String): ResourceResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.loadResource(ResourceRequest(requestId = requestId, snapshotId = snapshotId, path = path))
        }
    }

    /** Loads tag definitions for one pinned [snapshotId]. */
    public suspend fun tags(snapshotId: String): TagsResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.tags(TagsRequest(requestId = requestId, snapshotId = snapshotId))
        }
    }

    /** Loads frequency, pitch, and IPA metadata for [keys] in key order. */
    public suspend fun termMeta(keys: List<TermKey>): TermMetaResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.termMeta(TermMetaRequest(requestId = requestId, keys = keys))
        }
    }

    // -------------------------------------------------------------------------
    // Low-level lookup & article loading
    // -------------------------------------------------------------------------

    /** Exact term or reading lookup. */
    public suspend fun lookupExact(query: String, limit: Int = 20): ExactLookupResponse {
        require(limit > 0) { "limit must be positive" }
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.lookupExact(ExactLookupRequest(requestId = requestId, query = query, limit = limit.toUInt()))
        }
    }

    /** Exact span lookup at [position] in [text]. */
    public suspend fun lookupAt(
        text: String,
        position: Int,
        unit: CoordinateUnit = CoordinateUnit.UTF16_CODE_UNITS,
        options: LookupAtOptions = LookupAtOptions(),
    ): LookupAtResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.lookupAt(
                LookupAtRequest(
                    requestId = requestId,
                    text = text,
                    position = position.toPosition(),
                    unit = unit,
                    options = options,
                ),
            )
        }
    }

    /** Full Japanese normalization and deinflection lookup over [query]. */
    public suspend fun lookupJapanese(
        query: String,
        options: JapaneseLookupOptions,
    ): JapaneseLookupResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.lookupJapanese(
                JapaneseLookupRequest(requestId = requestId, query = query, options = options),
            )
        }
    }

    /** Japanese normalization and deinflection lookup at [position] in [text]. */
    public suspend fun lookupJapaneseAt(
        text: String,
        position: Int,
        unit: CoordinateUnit = CoordinateUnit.UTF16_CODE_UNITS,
        options: JapaneseLookupOptions,
    ): JapaneseLookupAtResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.lookupJapaneseAt(
                JapaneseLookupAtRequest(
                    requestId = requestId,
                    text = text,
                    position = position.toPosition(),
                    unit = unit,
                    options = options,
                ),
            )
        }
    }

    /** Traverses outgoing `FormOf` links from [entry]. */
    public suspend fun resolveFormOf(entry: EntryRef, options: FormOfOptions): FormOfResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.resolveFormOf(FormOfRequest(requestId = requestId, entry = entry, options = options))
        }
    }

    /** Loads the article body for a single [EntryRef]. */
    public suspend fun loadArticle(entry: EntryRef): ArticleResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.loadArticle(ArticleRequest(requestId = requestId, entry = entry))
        }
    }

    /** Loads article bodies for multiple [EntryRef] items under one lock. */
    public suspend fun loadArticles(entries: List<EntryRef>): ArticlesResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.loadArticles(ArticlesRequest(requestId = requestId, entries = entries))
        }
    }

    override fun close() {
        ffi.close()
    }
}
