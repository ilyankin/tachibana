package io.github.ilyankin.bench

import java.io.ByteArrayOutputStream
import java.io.Closeable
import java.nio.file.Files
import java.security.MessageDigest
import java.util.concurrent.Executors
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import uniffi.ffi_bench_fixture.BenchHandle
import uniffi.ffi_bench_fixture.BenchRecord
import uniffi.ffi_bench_fixture.FfiBenchFixture
import uniffi.tachibana.AnalyzeTextRequest
import uniffi.tachibana.ContextPolicies
import uniffi.tachibana.CoordinateUnit
import uniffi.tachibana.FormOfOptions
import uniffi.tachibana.HostEngineOptions
import uniffi.tachibana.HostFrequency
import uniffi.tachibana.ImportRequest
import uniffi.tachibana.JapaneseLookupAtRequest
import uniffi.tachibana.JapaneseLookupOptions
import uniffi.tachibana.JapaneseRanking
import uniffi.tachibana.LoadSelectedRequest
import uniffi.tachibana.MorphologyGroups
import uniffi.tachibana.NormalizationOptions
import uniffi.tachibana.ResolutionId
import uniffi.tachibana.ResolveRequest
import uniffi.tachibana.ResourceRequest
import uniffi.tachibana.SelectedWordId
import uniffi.tachibana.TermKey
import uniffi.tachibana.TermMetaRequest
import uniffi.tachibana.TransformationRanking
import uniffi.tachibana_ffi.FfiCancellation
import uniffi.tachibana_ffi.FfiCatalog
import uniffi.tachibana_ffi.FfiEngine
import uniffi.tachibana_ffi.FfiImportJob
import uniffi.tachibana_ffi.FfiSession
import uniffi.tachibana_ffi.FfiSudachi

internal object FfmFixtureData {
    private const val STRING_SEED_UNIT = "🍣食べる日本語テストa"
    const val ADD_A = 41_234_567_890_123L
    const val ADD_B = -987_654_321_098L
    const val ADD_EXPECTED = 40_246_913_569_025L
    const val HANDLE_SEED = 123_456_789L
    const val RESOURCE_PATH = "styles.css"
    const val RESOURCE_TEXT = ".entry { color: #111; line-height: 1.5; }"
    const val RESOURCE_SHA256 = "7aada6540f170eb93e9429bd57b535bacb277415e990e62a5cddac2574721ecd"
    const val LARGE_ARTICLE_COUNT = 16
    const val LARGE_ARTICLE_REPEAT = 256

    fun buildString(codePoints: Int): String {
        val seed = STRING_SEED_UNIT.codePoints().toArray()
        val sb = StringBuilder(codePoints * 2)
        for (i in 0 until codePoints) sb.appendCodePoint(seed[i % seed.size])
        return sb.toString()
    }

    fun buildBytes(len: Int): ByteArray = ByteArray(len) { idx -> ((idx * 31 + 17) and 0xff).toByte() }

    fun buildRecords(count: Int): List<BenchRecord> = List(count) { idx ->
        BenchRecord(idx.toLong(), (idx % 1000) - 500, "食べる$idx", "たべる$idx", listOf("v1", "ichidan"))
    }

    fun sha256Hex(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    fun fnv1a64(bytes: ByteArray): Long {
        var hash = -3750763034362895579L // 0xcbf29ce484222325uL
        for (b in bytes) {
            hash = hash xor (b.toLong() and 0xffL)
            hash *= 1099511628211L // 0x100000001b3uL
        }
        return hash
    }

    fun buildBenchmarkZip(): ByteArray {
        val bytes = ByteArrayOutputStream()
        ZipOutputStream(bytes).use { zip ->
            fun entry(name: String, content: String) {
                zip.putNextEntry(ZipEntry(name))
                zip.write(content.encodeToByteArray())
                zip.closeEntry()
            }
            entry("index.json", """{"title":"BenchDict","format":3,"revision":"1","sequenced":true}""")
            entry(
                "tag_bank_1.json",
                """[["v1","partOfSpeech",1,"Ichidan verb",0],["n","partOfSpeech",2,"Noun",0]]""",
            )
            val rows = buildString {
                append('[')
                append("""["食べる","たべる","v1","v1",10,["to eat"],1,""],""")
                append("""["生","なま","n","",8,["raw"],2,""],""")
                append("""["生","せい","n","",6,["life"],3,""],""")
                append("""["葡萄","ぶどう","n","",5,["grapes"],4,""],""")
                append("""["武道","ぶどう","n","",5,["martial arts"],5,""]""")
                val bodyUnit = "猫".repeat(LARGE_ARTICLE_REPEAT)
                for (i in 0 until LARGE_ARTICLE_COUNT) {
                    append(',')
                    append(
                        """["猫","ねこ","n","",5,[{"content":{"content":"$i $bodyUnit","tag":"span"},"type":"structured-content"}],${100 + i},""]""",
                    )
                }
                append(']')
            }
            entry("term_bank_1.json", rows)
            entry(
                "term_meta_bank_1.json",
                """[["食べる","freq",{"reading":"たべる","frequency":120}],""" +
                    """["食べる","pitch",{"reading":"たべる","pitches":[{"position":2}]}],""" +
                    """["猫","freq",{"reading":"ねこ","frequency":450}]]""",
            )
            entry(RESOURCE_PATH, RESOURCE_TEXT)
        }
        return bytes.toByteArray()
    }

    /**
     * Java FFM bindings emit no default parameter values, so constructing JapaneseLookupOptions
     * requires supplying all 14 fields explicitly (recorded as a Java/Kotlin ergonomic cost).
     */
    fun defaultJapaneseLookupOptions(): JapaneseLookupOptions = JapaneseLookupOptions(
        20,
        32,
        1024,
        128,
        8,
        null as NormalizationOptions?,
        null as FormOfOptions?,
        JapaneseRanking.LEXICAL,
        TransformationRanking.PATH_LENGTH,
        false,
        MorphologyGroups(true, true, true, true, false),
        0,
        ContextPolicies(false, false, false, false, false, false, false, false, false),
        0,
    )
}

/** Java FFM (uniffi-bindgen-java 0.5.2 / JDK 25) transport operations called by [BridgeBenchmark]. */
class TransportOps(sudachiPath: String?) : Closeable {
    private val storeDir = Files.createTempDirectory("tachibana-jmh-ffm-").toFile()
    private val snapshotId: String
    private val ffiSudachi: FfiSudachi?
    private val ffiEngine: FfiEngine
    private val ffiSession: FfiSession
    private val cancel = FfiCancellation()
    private val preparedResId: ResolutionId
    private val preparedWordIds: List<SelectedWordId>
    private val worker = Executors.newSingleThreadExecutor()
    private val dispatcher = worker.asCoroutineDispatcher()

    private val str16 = FfmFixtureData.buildString(16)
    private val str256 = FfmFixtureData.buildString(256)
    private val str4096 = FfmFixtureData.buildString(4096)
    private val bytes1K = FfmFixtureData.buildBytes(1024)
    private val bytes64K = FfmFixtureData.buildBytes(65_536)
    private val recs1 = FfmFixtureData.buildRecords(1)
    private val recs1000 = FfmFixtureData.buildRecords(1000)

    // Note: unsigned u32/u64 become signed int/long; optional fields require explicit null/emptyList.
    private val resolveReq = ResolveRequest(2, 1L, TAP_TEXT, TAP_POS, CoordinateUnit.UTF16_CODE_UNITS, null, null, emptyList())
    private val loadSelectedReq: LoadSelectedRequest
    private val jpAtReq = JapaneseLookupAtRequest(
        2L,
        TAP_TEXT,
        TAP_POS,
        CoordinateUnit.UTF16_CODE_UNITS,
        FfmFixtureData.defaultJapaneseLookupOptions(),
    )
    private val analyzeReq = AnalyzeTextRequest(3L, TAP_TEXT)
    private val termMetaReq = TermMetaRequest(
        4L,
        listOf(TermKey("食べる", "たべる"), TermKey("猫", "ねこ")),
    )
    private val resourceReq: ResourceRequest

    init {
        FfiCatalog.open(storeDir.path).use { catalog ->
            FfiImportJob().use { job ->
                snapshotId = catalog.importBytes(
                    FfmFixtureData.buildBenchmarkZip(),
                    ImportRequest(null),
                    job,
                ).snapshotId()
            }
        }
        val opts = HostEngineOptions(HostFrequency.Off())
        if (!sudachiPath.isNullOrBlank()) {
            ffiSudachi = FfiSudachi.open(sudachiPath)
            ffiEngine = FfiEngine.openWithSudachi(storeDir.path, opts, ffiSudachi)
        } else {
            ffiSudachi = null
            ffiEngine = FfiEngine.open(storeDir.path, opts)
        }
        ffiSession = ffiEngine.session()
        val res = ffiSession.resolve(resolveReq, cancel)
        preparedResId = res.resolutionId()
        preparedWordIds = res.words().map { it.id() }
        loadSelectedReq = LoadSelectedRequest(2, 10L, preparedResId, preparedWordIds)
        resourceReq = ResourceRequest(5L, snapshotId, FfmFixtureData.RESOURCE_PATH)
    }

    fun noop() = FfiBenchFixture.noop()
    fun addI64(): Long = FfiBenchFixture.addI64(FfmFixtureData.ADD_A, FfmFixtureData.ADD_B)
    fun echoString16(): String = FfiBenchFixture.echoString(str16)
    fun echoString256(): String = FfiBenchFixture.echoString(str256)
    fun echoString4096(): String = FfiBenchFixture.echoString(str4096)
    fun checksumString256(): Long = FfiBenchFixture.checksumString(str256)
    fun prebuiltString256(): String = FfiBenchFixture.prebuiltString(256)
    fun echoBytes1K(): ByteArray = FfiBenchFixture.echoBytes(bytes1K)
    fun echoBytes64K(): ByteArray = FfiBenchFixture.echoBytes(bytes64K)
    fun echoRecords1(): List<BenchRecord> = FfiBenchFixture.echoRecords(recs1)
    fun echoRecords1000(): List<BenchRecord> = FfiBenchFixture.echoRecords(recs1000)
    fun handleLifecycle(): Long = BenchHandle(FfmFixtureData.HANDLE_SEED).use { it.value() }

    fun genResolveAndRelease(): Int {
        val res = ffiSession.resolve(resolveReq, cancel)
        val count = res.words().size
        ffiSession.releaseResolution(res.resolutionId())
        return count
    }

    fun genLoadSelected(): Int = ffiSession.loadSelected(loadSelectedReq, cancel).words().size
    fun genLookupWords(): Int = ffiSession.lookupWords(resolveReq, cancel).words().size
    fun genLookupJapaneseAt(): Int = ffiSession.lookupJapaneseAt(jpAtReq).hits().size
    fun genAnalyzeText(): Int = ffiSession.analyzeText(analyzeReq).tokens().size
    fun genTermMeta(): Int = ffiSession.termMeta(termMetaReq).items().size
    fun genLoadResource(): Int = ffiSession.loadResource(resourceReq).bytes()?.size ?: 0

    /**
     * Equivalent Kotlin suspend wrapper over Java FFM (same dispatcher hop + cancellation token
     * lifecycle + explicit handle cleanup as OxiKT's TachibanaSession.resolve/loadWords).
     */
    fun kotlinTapEndToEnd(): Int = runBlocking {
        val token = FfiCancellation()
        try {
            val res = withContext(dispatcher) {
                val req = ResolveRequest(
                    2,
                    100L,
                    TAP_TEXT,
                    TAP_POS,
                    CoordinateUnit.UTF16_CODE_UNITS,
                    null,
                    null,
                    emptyList(),
                )
                ffiSession.resolve(req, token)
            }
            try {
                val ids = res.words().map { it.id() }
                val loaded = withContext(dispatcher) {
                    ffiSession.loadSelected(LoadSelectedRequest(2, 101L, res.resolutionId(), ids), token)
                }
                loaded.words().size
            } finally {
                ffiSession.releaseResolution(res.resolutionId())
            }
        } finally {
            token.close()
        }
    }

    override fun close() {
        ffiSession.releaseResolution(preparedResId)
        cancel.close()
        ffiSession.close()
        ffiEngine.close()
        ffiSudachi?.close()
        dispatcher.close()
        worker.shutdownNow()
        storeDir.deleteRecursively()
    }

    companion object {
        private const val TAP_TEXT = "🍣食べました"
        private const val TAP_POS = 2
    }
}
