package io.github.ilyankin.bench

import dev.oxikt.ffi_bench_fixture.BenchHandle
import dev.oxikt.ffi_bench_fixture.BenchRecord
import dev.oxikt.ffi_bench_fixture.addI64 as ffiAddI64
import dev.oxikt.ffi_bench_fixture.checksumBytes as ffiChecksumBytes
import dev.oxikt.ffi_bench_fixture.checksumRecords as ffiChecksumRecords
import dev.oxikt.ffi_bench_fixture.checksumString as ffiChecksumString
import dev.oxikt.ffi_bench_fixture.echoBytes as ffiEchoBytes
import dev.oxikt.ffi_bench_fixture.echoRecords as ffiEchoRecords
import dev.oxikt.ffi_bench_fixture.echoString as ffiEchoString
import dev.oxikt.ffi_bench_fixture.liveHandleCount as ffiLiveHandleCount
import dev.oxikt.ffi_bench_fixture.noop as ffiNoop
import dev.oxikt.ffi_bench_fixture.prebuiltBytes as ffiPrebuiltBytes
import dev.oxikt.ffi_bench_fixture.prebuiltRecords as ffiPrebuiltRecords
import dev.oxikt.ffi_bench_fixture.prebuiltString as ffiPrebuiltString
import io.github.ilyankin.tachibana.Tachibana
import io.github.ilyankin.tachibana.TachibanaOptions
import io.github.ilyankin.tachibana.TachibanaCatalog
import io.github.ilyankin.tachibana.TachibanaEngine
import io.github.ilyankin.tachibana.TachibanaSession
import io.github.ilyankin.tachibana.TachibanaSudachi
import io.github.ilyankin.tachibana.benchmark.ParityTest
import io.github.ilyankin.tachibana.benchmark.PayloadCases
import io.github.ilyankin.tachibana.benchmark.PayloadRecord
import io.github.ilyankin.tachibana.benchmark.PayloadTransport
import java.io.Closeable
import java.nio.file.Files
import java.util.concurrent.Executors
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.runBlocking
import uniffi.tachibana.AnalyzeTextRequest
import uniffi.tachibana.CoordinateUnit
import uniffi.tachibana.HostEngineOptions
import uniffi.tachibana.HostFrequency
import uniffi.tachibana.JapaneseLookupAtRequest
import uniffi.tachibana.JapaneseLookupOptions
import uniffi.tachibana.JapaneseRanking
import uniffi.tachibana.LoadSelectedRequest
import uniffi.tachibana.ResolutionId
import uniffi.tachibana.ResolveRequest
import uniffi.tachibana.ResourceRequest
import uniffi.tachibana.SelectedWordId
import uniffi.tachibana.TermKey
import uniffi.tachibana.TermMetaRequest
import uniffi.tachibana.TransformationRanking
import uniffi.tachibana_ffi.FfiCancellation
import uniffi.tachibana_ffi.FfiEngine
import uniffi.tachibana_ffi.FfiSession
import uniffi.tachibana_ffi.FfiSudachi

object JnaPayloadTransport : PayloadTransport {
    override val name: String = "jvm-jna"
    override fun noop() = ffiNoop()
    override fun addI64(a: Long, b: Long): Long = ffiAddI64(a, b)
    override fun echoString(input: String): String = ffiEchoString(input)
    override fun checksumString(input: String): ULong = ffiChecksumString(input)
    override fun prebuiltString(codePoints: UInt): String = ffiPrebuiltString(codePoints)
    override fun echoBytes(input: ByteArray): ByteArray = ffiEchoBytes(input)
    override fun checksumBytes(input: ByteArray): ULong = ffiChecksumBytes(input)
    override fun prebuiltBytes(len: UInt): ByteArray = ffiPrebuiltBytes(len)
    override fun echoRecords(records: List<PayloadRecord>): List<PayloadRecord> =
        ffiEchoRecords(records.map { BenchRecord(it.id, it.score, it.term, it.reading, it.tags) })
            .map { PayloadRecord(it.id, it.score, it.term, it.reading, it.tags) }
    override fun checksumRecords(records: List<PayloadRecord>): ULong =
        ffiChecksumRecords(records.map { BenchRecord(it.id, it.score, it.term, it.reading, it.tags) })
    override fun prebuiltRecords(count: UInt): List<PayloadRecord> =
        ffiPrebuiltRecords(count).map { PayloadRecord(it.id, it.score, it.term, it.reading, it.tags) }
    override fun createReadAndReleaseHandle(seed: ULong): ULong =
        BenchHandle(seed).use { it.value() }
    override fun liveHandleCount(): ULong = ffiLiveHandleCount()
}

/** OxiKT 1.5.0 / JNA transport operations called directly by [BridgeBenchmark]. */
class TransportOps(sudachiPath: String?) : Closeable {
    private val storeDir = Files.createTempDirectory("tachibana-jmh-jna-").toFile()
    private val snapshotId: String
    private val ffiSudachi: FfiSudachi?
    private val ffiEngine: FfiEngine
    private val ffiSession: FfiSession
    private val cancel = FfiCancellation()
    private val preparedResId: ResolutionId
    private val preparedWordIds: List<SelectedWordId>
    private val worker = Executors.newSingleThreadExecutor()
    private val dispatcher = worker.asCoroutineDispatcher()
    private val kotlinSudachi: TachibanaSudachi?
    private val kotlinEngine: TachibanaEngine
    private val kotlinSession: TachibanaSession

    private val str16 = ParityTest.buildString(16)
    private val str256 = ParityTest.buildString(256)
    private val str4096 = ParityTest.buildString(4096)
    private val bytes1K = ParityTest.buildBytes(1024)
    private val bytes64K = ParityTest.buildBytes(65_536)
    private val recs1 = PayloadCases.buildRecords(1).map { BenchRecord(it.id, it.score, it.term, it.reading, it.tags) }
    private val recs1000 = PayloadCases.buildRecords(1000).map { BenchRecord(it.id, it.score, it.term, it.reading, it.tags) }

    private val resolveReq = ResolveRequest(2u, 1uL, TAP_TEXT, TAP_POS, CoordinateUnit.UTF16_CODE_UNITS)
    private val loadSelectedReq: LoadSelectedRequest
    private val jpAtReq = JapaneseLookupAtRequest(
        requestId = 2uL,
        text = TAP_TEXT,
        position = TAP_POS,
        unit = CoordinateUnit.UTF16_CODE_UNITS,
        options = JapaneseLookupOptions(
            ranking = JapaneseRanking.LEXICAL,
            transformationRanking = TransformationRanking.PATH_LENGTH,
        ),
    )
    private val analyzeReq = AnalyzeTextRequest(requestId = 3uL, text = TAP_TEXT)
    private val termMetaReq = TermMetaRequest(
        requestId = 4uL,
        keys = listOf(TermKey("食べる", "たべる"), TermKey("猫", "ねこ")),
    )
    private val resourceReq: ResourceRequest

    init {
        snapshotId = runBlocking {
            TachibanaCatalog.open(storeDir.path).use { catalog ->
                catalog.importBytes(ParityTest.buildBenchmarkZip()).snapshotId
            }
        }
        val opts = HostEngineOptions(frequency = HostFrequency.Off)
        if (!sudachiPath.isNullOrBlank()) {
            ffiSudachi = FfiSudachi.open(sudachiPath)
            ffiEngine = FfiEngine.openWithSudachi(storeDir.path, opts, ffiSudachi)
            kotlinSudachi = runBlocking { TachibanaSudachi.open(sudachiPath) }
            kotlinEngine = runBlocking {
                TachibanaEngine.open(storeDir.path, sudachi = kotlinSudachi, dispatcher = dispatcher)
            }
        } else {
            ffiSudachi = null
            ffiEngine = FfiEngine.open(storeDir.path, opts)
            kotlinSudachi = null
            kotlinEngine = runBlocking { TachibanaEngine.open(storeDir.path, dispatcher = dispatcher) }
        }
        ffiSession = ffiEngine.session()
        kotlinSession = runBlocking { kotlinEngine.session() }
        val res = ffiSession.resolve(resolveReq, cancel)
        preparedResId = res.resolutionId
        preparedWordIds = res.words.map { it.id }
        loadSelectedReq = LoadSelectedRequest(2u, 10uL, preparedResId, preparedWordIds)
        resourceReq = ResourceRequest(5uL, snapshotId, ParityTest.RESOURCE_PATH)
    }

    fun noop() = ffiNoop()
    fun addI64(): Long = ffiAddI64(PayloadCases.ADD_A, PayloadCases.ADD_B)
    fun echoString16(): String = ffiEchoString(str16)
    fun echoString256(): String = ffiEchoString(str256)
    fun echoString4096(): String = ffiEchoString(str4096)
    fun checksumString256(): Long = ffiChecksumString(str256).toLong()
    fun prebuiltString256(): String = ffiPrebuiltString(256u)
    fun echoBytes1K(): ByteArray = ffiEchoBytes(bytes1K)
    fun echoBytes64K(): ByteArray = ffiEchoBytes(bytes64K)
    fun echoRecords1(): List<BenchRecord> = ffiEchoRecords(recs1)
    fun echoRecords1000(): List<BenchRecord> = ffiEchoRecords(recs1000)
    fun handleLifecycle(): Long = BenchHandle(PayloadCases.HANDLE_SEED).use { it.value().toLong() }

    fun genResolveAndRelease(): Int {
        val res = ffiSession.resolve(resolveReq, cancel)
        val count = res.words.size
        ffiSession.releaseResolution(res.resolutionId)
        return count
    }

    fun genLoadSelected(): Int = ffiSession.loadSelected(loadSelectedReq, cancel).words.size
    fun genLookupWords(): Int = ffiSession.lookupWords(resolveReq, cancel).words.size
    fun genLookupJapaneseAt(): Int = ffiSession.lookupJapaneseAt(jpAtReq).hits.size
    fun genAnalyzeText(): Int = ffiSession.analyzeText(analyzeReq).tokens.size
    fun genTermMeta(): Int = ffiSession.termMeta(termMetaReq).items.size
    fun genLoadResource(): Int = ffiSession.loadResource(resourceReq).bytes?.size ?: 0

    private val managed = lazy {
        runBlocking {
            Tachibana.open(storeDir.path, TachibanaOptions(sudachi = kotlinSudachi, dispatcher = dispatcher))
        }
    }

    fun managedTap(): Int = runBlocking {
        managed.value.withResolution(TAP_TEXT, TAP_POS.toInt()) { it.loadAll().size }
    }

    fun kotlinTapEndToEnd(): Int = runBlocking {
        kotlinSession.resolve(TAP_TEXT, TAP_POS.toInt()).use { handle ->
            handle.loadAll().size
        }
    }

    override fun close() {
        ffiSession.releaseResolution(preparedResId)
        cancel.close()
        if (managed.isInitialized()) managed.value.close()
        kotlinSession.close()
        kotlinEngine.close()
        kotlinSudachi?.close()
        ffiSession.close()
        ffiEngine.close()
        ffiSudachi?.close()
        dispatcher.close()
        worker.shutdownNow()
        storeDir.deleteRecursively()
    }

    companion object {
        private const val TAP_TEXT = "🍣食べました"
        private const val TAP_POS = 2u
    }
}
