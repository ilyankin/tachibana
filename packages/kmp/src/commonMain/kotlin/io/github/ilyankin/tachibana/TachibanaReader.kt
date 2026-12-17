package io.github.ilyankin.tachibana

import kotlin.concurrent.atomics.AtomicReference
import kotlin.concurrent.atomics.ExperimentalAtomicApi
import uniffi.tachibana.AnalyzeTextResponse
import uniffi.tachibana.CoordinateUnit
import uniffi.tachibana.DictionaryInfo
import uniffi.tachibana.LookupWordsResponse
import uniffi.tachibana.MetadataResponse
import uniffi.tachibana.ResourceResponse
import uniffi.tachibana.TagsResponse
import uniffi.tachibana.TermKey
import uniffi.tachibana.TermMetaResponse

/** A borrowed view of one session, valid only inside [Tachibana.withReader]. */
@OptIn(ExperimentalAtomicApi::class)
public class TachibanaReader internal constructor(session: TachibanaSession) {
    private val active = AtomicReference<TachibanaSession?>(session)
    private val session get() = checkNotNull(active.load()) { "Reader scope has ended" }

    internal fun expire() = active.store(null)

    public val dictionaries: List<DictionaryInfo> get() = session.dictionaries
    public val hasContextAnalyzer: Boolean get() = session.hasContextAnalyzer
    public val hasFrequencyDictionary: Boolean get() = session.hasFrequencyDictionary

    public suspend fun lookupWords(
        text: String,
        position: Int,
        options: ResolveOptions = defaultOptions,
        unit: CoordinateUnit = CoordinateUnit.UTF16_CODE_UNITS,
    ): LookupWordsResponse = session.lookupWords(text, position, options, unit)

    public suspend fun <T> withResolution(
        text: String,
        position: Int,
        options: ResolveOptions = defaultOptions,
        unit: CoordinateUnit = CoordinateUnit.UTF16_CODE_UNITS,
        block: suspend (ResolutionHandle) -> T,
    ): T = session.withResolution(text, position, options, unit, block)

    public suspend fun analyzeText(text: String): AnalyzeTextResponse = session.analyzeText(text)
    public suspend fun metadata(snapshotId: String): MetadataResponse = session.metadata(snapshotId)
    public suspend fun tags(snapshotId: String): TagsResponse = session.tags(snapshotId)
    public suspend fun termMeta(keys: List<TermKey>): TermMetaResponse = session.termMeta(keys)
    public suspend fun loadResource(snapshotId: String, path: String): ResourceResponse =
        session.loadResource(snapshotId, path)
}
