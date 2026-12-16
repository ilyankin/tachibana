package io.github.ilyankin.tachibana

import kotlin.concurrent.atomics.AtomicBoolean
import kotlin.concurrent.atomics.AtomicLong
import kotlin.concurrent.atomics.ExperimentalAtomicApi
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.withContext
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
import uniffi.tachibana.LoadSelectedResponse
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
import uniffi.tachibana_ffi.FfiCancellation
import uniffi.tachibana_ffi.FfiSession
import uniffi.tachibana_ffi.contractSchemaVersion

/**
 * Scoped handle to a lazy [TachibanaSession.resolve] decision.
 *
 * Always close via [use] (even when [words] is empty) to release the handle from the session's
 * 32-resolution registry and avoid `ContractErrorCode.RESOLUTION_CAPACITY`.
 */
@OptIn(ExperimentalAtomicApi::class)
public class ResolutionHandle internal constructor(
    public val response: ResolveResponse,
    private val session: TachibanaSession,
) : AutoCloseable {

    private val released = AtomicBoolean(false)

    public val resolutionId: ResolutionId get() = response.resolutionId
    public val decision: LookupDecision get() = response.decision
    public val words: List<SelectedWord> get() = response.words

    /** Loads definitions for the requested [wordIds] in original display order. */
    public suspend fun loadSelected(wordIds: List<SelectedWordId>): LoadSelectedResponse =
        session.loadSelected(resolutionId = resolutionId, wordIds = wordIds)

    /** Convenience overload accepting [SelectedWord] items from [words]. */
    public suspend fun loadWords(words: List<SelectedWord>): LoadSelectedResponse =
        loadSelected(words.map { it.id })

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
    private val dispatcher: CoroutineDispatcher,
) : AutoCloseable {

    private val nextRequestId = AtomicLong(1L)
    private val schemaVersion: UInt = contractSchemaVersion()

    /** Pinned dictionary snapshots visible to this session in priority order. */
    public val dictionaries: List<DictionaryInfo> by lazy { ffi.dictionaries() }

    /** Whether an enabled installed frequency dictionary is active in this session. */
    public val hasFrequencyDictionary: Boolean
        get() = ffi.hasFrequencyDictionary()

    /** Whether a context analyzer (such as Sudachi) is attached to this session. */
    public val hasContextAnalyzer: Boolean
        get() = ffi.hasContextAnalyzer()

    private fun allocateRequestId(): ULong = nextRequestId.fetchAndAdd(1L).toULong()

    // -------------------------------------------------------------------------
    // Contract v2 reader API
    // -------------------------------------------------------------------------

    /**
     * Resolves a tap position without loading article bodies.
     *
     * Close the returned [ResolutionHandle] with [use] even when [ResolutionHandle.words] is empty.
     * [position] defaults to UTF-16 code units matching `kotlin.String` indices.
     */
    public suspend fun resolve(
        text: String,
        position: UInt,
        unit: CoordinateUnit = CoordinateUnit.UTF16_CODE_UNITS,
        context: ContextMode? = null,
        maxWords: UInt? = null,
        ruby: List<Ruby> = emptyList(),
    ): ResolutionHandle {
        val request = ResolveRequest(
            schemaVersion = schemaVersion,
            requestId = allocateRequestId(),
            text = text,
            position = position,
            unit = unit,
            context = context,
            maxWords = maxWords,
            ruby = ruby,
        )
        val token = FfiCancellation()
        val response = try {
            runCancellable(dispatcher = dispatcher, onCancel = { token.cancel() }) {
                ffi.resolve(request, token)
            }
        } finally {
            token.close()
        }
        return ResolutionHandle(response = response, session = this)
    }

    /** Loads definitions for [wordIds] belonging to [resolutionId] in display order. */
    public suspend fun loadSelected(
        resolutionId: ResolutionId,
        wordIds: List<SelectedWordId>,
    ): LoadSelectedResponse {
        val request = LoadSelectedRequest(
            schemaVersion = schemaVersion,
            requestId = allocateRequestId(),
            resolutionId = resolutionId,
            wordIds = wordIds,
        )
        val token = FfiCancellation()
        return try {
            runCancellable(dispatcher = dispatcher, onCancel = { token.cancel() }) {
                ffi.loadSelected(request, token)
            }
        } finally {
            token.close()
        }
    }

    /** Releases [resolutionId] on this session (idempotent for the owning session). */
    public suspend fun releaseResolution(resolutionId: ResolutionId): Unit = withContext(dispatcher) {
        mapFfiErrors { ffi.releaseResolution(resolutionId) }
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
        position: UInt,
        unit: CoordinateUnit = CoordinateUnit.UTF16_CODE_UNITS,
        context: ContextMode? = null,
        maxWords: UInt? = null,
        ruby: List<Ruby> = emptyList(),
    ): LookupWordsResponse {
        val request = ResolveRequest(
            schemaVersion = schemaVersion,
            requestId = allocateRequestId(),
            text = text,
            position = position,
            unit = unit,
            context = context,
            maxWords = maxWords,
            ruby = ruby,
        )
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
    public suspend fun lookupExact(query: String, limit: UInt = 20u): ExactLookupResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.lookupExact(ExactLookupRequest(requestId = requestId, query = query, limit = limit))
        }
    }

    /** Exact span lookup at [position] in [text]. */
    public suspend fun lookupAt(
        text: String,
        position: UInt,
        unit: CoordinateUnit = CoordinateUnit.UTF16_CODE_UNITS,
        options: LookupAtOptions = LookupAtOptions(),
    ): LookupAtResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.lookupAt(
                LookupAtRequest(
                    requestId = requestId,
                    text = text,
                    position = position,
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
        position: UInt,
        unit: CoordinateUnit = CoordinateUnit.UTF16_CODE_UNITS,
        options: JapaneseLookupOptions,
    ): JapaneseLookupAtResponse {
        val requestId = allocateRequestId()
        return runCancellable(dispatcher = dispatcher, onCancel = { ffi.cancel(requestId) }) {
            ffi.lookupJapaneseAt(
                JapaneseLookupAtRequest(
                    requestId = requestId,
                    text = text,
                    position = position,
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
