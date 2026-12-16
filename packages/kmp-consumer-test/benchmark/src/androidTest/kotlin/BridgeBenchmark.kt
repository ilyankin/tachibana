package io.github.ilyankin.consumer.benchmark

import android.os.Bundle
import android.os.Process
import android.os.SystemClock
import android.os.Trace
import android.util.Log
import androidx.benchmark.junit4.BenchmarkRule
import androidx.benchmark.junit4.measureRepeated
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.ilyankin.tachibana.TachibanaCatalog
import io.github.ilyankin.tachibana.TachibanaEngine
import io.github.ilyankin.tachibana.TachibanaSession
import io.github.ilyankin.tachibana.TachibanaSudachi
import io.github.ilyankin.tachibana.benchmark.ParityTest
import java.io.File
import java.util.UUID
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.ExecutorCoroutineDispatcher
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.AfterClass
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.tachibana.AnalyzeTextRequest
import uniffi.tachibana.CoordinateUnit
import uniffi.tachibana.HostEngineOptions
import uniffi.tachibana.HostFrequency
import uniffi.tachibana.JapaneseLookupAtRequest
import uniffi.tachibana.JapaneseLookupOptions
import uniffi.tachibana.JapaneseRanking
import uniffi.tachibana.LoadSelectedRequest
import uniffi.tachibana.ResolveRequest
import uniffi.tachibana.ResourceRequest
import uniffi.tachibana.TermKey
import uniffi.tachibana.TermMetaRequest
import uniffi.tachibana.TransformationRanking
import uniffi.tachibana_ffi.FfiCancellation
import uniffi.tachibana_ffi.FfiEngine
import uniffi.tachibana_ffi.FfiSession
import uniffi.tachibana_ffi.FfiSudachi
import uniffi.tachibana_ffi.contractSchemaVersion

private fun prepareOptionalSudachi(): File? {
    val instrumentation = InstrumentationRegistry.getInstrumentation()
    val args = InstrumentationRegistry.getArguments()
    if (args.getString("expectSudachi") != "true") return null
    val target = instrumentation.targetContext
    val dic = File(target.filesDir, "bench-system.dic")
    if (!dic.exists()) {
        instrumentation.context.assets.open("system.dic").use { src ->
            dic.outputStream().use { src.copyTo(it) }
        }
    }
    return dic
}

@RunWith(AndroidJUnit4::class)
class BridgeParityTest {
    @Test
    fun verifyPackagedReaderParity() {
        val target = InstrumentationRegistry.getInstrumentation().targetContext
        val tamperSpan = InstrumentationRegistry.getArguments().getString("tamperSpan") == "true"
        val storeDir = File(target.cacheDir, "parity-${UUID.randomUUID()}")
        val sudachi = prepareOptionalSudachi()
        try {
            ParityTest.verifyReader(
                storeDir = storeDir.path,
                sudachiPath = sudachi?.path,
                tamperSpan = tamperSpan,
            )
        } finally {
            storeDir.deleteRecursively()
        }
    }
}

@RunWith(AndroidJUnit4::class)
class BridgeBenchmark {
    @get:Rule
    val benchmarkRule = BenchmarkRule()

    @Test
    fun ffiResolve() {
        var reqId = 1uL
        val cancel = FfiCancellation()
        try {
            benchmarkRule.measureRepeated {
                val res = ffiSession.resolve(
                    ResolveRequest(
                        schemaVersion = 2u,
                        requestId = reqId++,
                        text = TAP_TEXT,
                        position = TAP_POS,
                        unit = CoordinateUnit.UTF16_CODE_UNITS,
                    ),
                    cancel,
                )
                runWithMeasurementDisabled {
                    check(res.words.isNotEmpty())
                    ffiSession.releaseResolution(res.resolutionId)
                }
            }
        } finally {
            cancel.close()
        }
    }

    @Test
    fun ffiLoadSelected() {
        var reqId = 10_000uL
        val cancel = FfiCancellation()
        try {
            benchmarkRule.measureRepeated {
                val prepared = runWithMeasurementDisabled {
                    ffiSession.resolve(
                        ResolveRequest(
                            schemaVersion = 2u,
                            requestId = reqId++,
                            text = TAP_TEXT,
                            position = TAP_POS,
                            unit = CoordinateUnit.UTF16_CODE_UNITS,
                        ),
                        cancel,
                    )
                }
                val loaded = ffiSession.loadSelected(
                    LoadSelectedRequest(
                        schemaVersion = 2u,
                        requestId = reqId++,
                        resolutionId = prepared.resolutionId,
                        wordIds = prepared.words.map { it.id },
                    ),
                    cancel,
                )
                runWithMeasurementDisabled {
                    check(loaded.words.isNotEmpty())
                    ffiSession.releaseResolution(prepared.resolutionId)
                }
            }
        } finally {
            cancel.close()
        }
    }

    @Test
    fun ffiLookupWords() {
        var reqId = 20_000uL
        val cancel = FfiCancellation()
        try {
            benchmarkRule.measureRepeated {
                val out = ffiSession.lookupWords(
                    ResolveRequest(
                        schemaVersion = 2u,
                        requestId = reqId++,
                        text = TAP_TEXT,
                        position = TAP_POS,
                        unit = CoordinateUnit.UTF16_CODE_UNITS,
                    ),
                    cancel,
                )
                runWithMeasurementDisabled { check(out.words.isNotEmpty()) }
            }
        } finally {
            cancel.close()
        }
    }

    @Test
    fun ffiLookupJapaneseAt() {
        var reqId = 30_000uL
        val options = JapaneseLookupOptions(
            ranking = JapaneseRanking.LEXICAL,
            transformationRanking = TransformationRanking.PATH_LENGTH,
        )
        benchmarkRule.measureRepeated {
            val out = ffiSession.lookupJapaneseAt(
                JapaneseLookupAtRequest(
                    requestId = reqId++,
                    text = TAP_TEXT,
                    position = TAP_POS,
                    unit = CoordinateUnit.UTF16_CODE_UNITS,
                    options = options,
                ),
            )
            runWithMeasurementDisabled { check(out.hits.isNotEmpty()) }
        }
    }

    @Test
    fun ffiAnalyzeText() {
        var reqId = 40_000uL
        benchmarkRule.measureRepeated {
            val out = ffiSession.analyzeText(
                AnalyzeTextRequest(requestId = reqId++, text = TAP_TEXT),
            )
            runWithMeasurementDisabled { check(out.requestId >= 40_000uL) }
        }
    }

    @Test
    fun ffiTermMeta() {
        var reqId = 50_000uL
        val keys = listOf(
            TermKey(term = "食べる", reading = "たべる"),
            TermKey(term = "猫", reading = "ねこ"),
        )
        benchmarkRule.measureRepeated {
            val out = ffiSession.termMeta(TermMetaRequest(requestId = reqId++, keys = keys))
            runWithMeasurementDisabled { check(out.items.size == 2) }
        }
    }

    @Test
    fun ffiLoadResource() {
        var reqId = 60_000uL
        benchmarkRule.measureRepeated {
            val out = ffiSession.loadResource(
                ResourceRequest(
                    requestId = reqId++,
                    snapshotId = snapshotId,
                    path = ParityTest.RESOURCE_PATH,
                ),
            )
            runWithMeasurementDisabled { check(out.bytes != null) }
        }
    }

    @Test
    fun publicTapEndToEnd() {
        benchmarkRule.measureRepeated {
            runBlocking {
                publicSession.resolve(TAP_TEXT, TAP_POS).use { handle ->
                    val loaded = handle.loadWords(handle.words)
                    check(loaded.words.isNotEmpty())
                }
            }
        }
    }

    /** Same tap as [publicTapEndToEnd], but all calls share one withContext hop on the session dispatcher. */
    @Test
    fun publicTapSingleHop() {
        benchmarkRule.measureRepeated {
            runBlocking {
                withContext(dispatcher) {
                    publicSession.resolve(TAP_TEXT, TAP_POS).use { handle ->
                        val loaded = handle.loadWords(handle.words)
                        check(loaded.words.isNotEmpty())
                    }
                }
            }
        }
    }

    /**
     * Not timed. Verifies the dispatch counts the handoff comparison relies on, on a separate engine whose
     * dispatcher counts `dispatch` calls, so the timed sessions carry no counting overhead.
     */
    @Test
    fun verifyDispatchCounts() = runBlocking {
        val counting = CountingDispatcher(dispatcher)
        val engine = TachibanaEngine.open(storeDir.path, dispatcher = counting)
        try {
            val session = engine.session()
            try {
                // Warm up so lazy initialization cannot add dispatches to the counted taps.
                session.resolve(TAP_TEXT, TAP_POS).use { it.loadWords(it.words) }

                counting.count.set(0)
                session.resolve(TAP_TEXT, TAP_POS).use { handle ->
                    check(handle.loadWords(handle.words).words.isNotEmpty())
                }
                val endToEnd = counting.count.get()

                counting.count.set(0)
                withContext(counting) {
                    session.resolve(TAP_TEXT, TAP_POS).use { handle ->
                        check(handle.loadWords(handle.words).words.isNotEmpty())
                    }
                }
                val singleHop = counting.count.get()

                Log.i("TachibanaDispatch", "DISPATCH_COUNTS endToEnd=$endToEnd singleHop=$singleHop")
                check(endToEnd == 2) { "publicTapEndToEnd dispatched $endToEnd times, expected 2" }
                check(singleHop == 1) { "publicTapSingleHop dispatched $singleHop times, expected 1" }
            } finally {
                session.close()
            }
        } finally {
            engine.close()
        }
    }

    /**
     * Not a measurement. Runs 50 taps inside a Perfetto window marked by trace sections; the caller records the
     * scheduler trace around this test (see experiments/ffi-benchmark/README.md).
     */
    @Test
    fun traceTapEndToEnd50() = runBlocking {
        repeat(500) { publicSession.resolve(TAP_TEXT, TAP_POS).use { it.loadWords(it.words) } }
        Thread.sleep(300)
        Trace.beginSection("tap50")
        repeat(50) {
            Trace.beginSection("tap")
            publicSession.resolve(TAP_TEXT, TAP_POS).use { handle ->
                check(handle.loadWords(handle.words).words.isNotEmpty())
            }
            Trace.endSection()
        }
        Trace.endSection()
        Thread.sleep(300)
    }

    @Test
    fun publicEmptyTapCleanup() {
        benchmarkRule.measureRepeated {
            runBlocking {
                publicSession.resolve("🛸", 0u).use { handle ->
                    check(handle.words.isEmpty())
                }
            }
        }
    }

    companion object {
        private const val TAP_TEXT = "🍣食べました"
        private const val TAP_POS = 2u

        private lateinit var storeDir: File
        private lateinit var snapshotId: String
        private var ffiSudachi: FfiSudachi? = null
        private lateinit var ffiEngine: FfiEngine
        private lateinit var ffiSession: FfiSession
        private var publicSudachi: TachibanaSudachi? = null
        private lateinit var publicEngine: TachibanaEngine
        private lateinit var publicSession: TachibanaSession
        private lateinit var worker: ExecutorService
        private lateinit var dispatcher: ExecutorCoroutineDispatcher

        @JvmStatic
        @BeforeClass
        fun setUpClass() = runBlocking {
            val args = InstrumentationRegistry.getArguments()
            val threads = args.getString("dispatcherThreads")?.toIntOrNull()?.coerceAtLeast(1) ?: 1
            worker = Executors.newFixedThreadPool(threads)
            dispatcher = worker.asCoroutineDispatcher()
            val target = InstrumentationRegistry.getInstrumentation().targetContext
            storeDir = File(target.cacheDir, "bench-store-${UUID.randomUUID()}")
            snapshotId = TachibanaCatalog.open(storeDir.path).use { catalog ->
                catalog.importBytes(ParityTest.buildBenchmarkZip()).snapshotId
            }
            val sudachiFile = prepareOptionalSudachi()
            val opts = HostEngineOptions(frequency = HostFrequency.Off)
            if (sudachiFile != null) {
                ffiSudachi = FfiSudachi.open(sudachiFile.path)
                ffiEngine = FfiEngine.openWithSudachi(storeDir.path, opts, ffiSudachi!!)
                publicSudachi = TachibanaSudachi.open(sudachiFile.path)
                publicEngine = TachibanaEngine.open(
                    storeDir.path,
                    sudachi = publicSudachi,
                    dispatcher = dispatcher,
                )
            } else {
                ffiEngine = FfiEngine.open(storeDir.path, opts)
                publicEngine = TachibanaEngine.open(storeDir.path, dispatcher = dispatcher)
            }
            ffiSession = ffiEngine.session()
            publicSession = publicEngine.session()
        }

        @JvmStatic
        @AfterClass
        fun tearDownClass() {
            publicSession.close()
            publicEngine.close()
            publicSudachi?.close()
            ffiSession.close()
            ffiEngine.close()
            ffiSudachi?.close()
            dispatcher.close()
            worker.shutdownNow()
            storeDir.deleteRecursively()
        }
    }
}

private class CountingDispatcher(private val delegate: CoroutineDispatcher) : CoroutineDispatcher() {
    val count = AtomicInteger()

    override fun isDispatchNeeded(context: CoroutineContext): Boolean = delegate.isDispatchNeeded(context)

    override fun dispatch(context: CoroutineContext, block: Runnable) {
        count.incrementAndGet()
        delegate.dispatch(context, block)
    }
}

/**
 * Cold-start single-sample probe. Invoke in a fresh process per sample via `adb shell am instrument`.
 */
@RunWith(AndroidJUnit4::class)
class BridgeColdStartTest {
    @Test
    fun prepareColdStartStore() = runBlocking {
        val store = coldStoreDir()
        store.deleteRecursively()
        TachibanaCatalog.open(store.path).use { catalog ->
            catalog.importBytes(ParityTest.buildBenchmarkZip())
        }
        prepareOptionalSudachi()
        Unit
    }

    @Test
    fun coldStartSingleSample() {
        val processStartNs = Process.getStartElapsedRealtime() * 1_000_000L
        val testEntryNs = SystemClock.elapsedRealtimeNanos()
        val store = coldStoreDir()
        check(store.exists()) { "Run prepareColdStartStore before coldStartSingleSample" }

        val t0 = SystemClock.elapsedRealtimeNanos()
        val schema = contractSchemaVersion()
        val t1 = SystemClock.elapsedRealtimeNanos()
        check(schema == 2u)

        val sudachiFile = File(
            InstrumentationRegistry.getInstrumentation().targetContext.filesDir,
            "bench-system.dic",
        ).takeIf {
            InstrumentationRegistry.getArguments().getString("expectSudachi") == "true" && it.exists()
        }
        val sudachi = sudachiFile?.let { FfiSudachi.open(it.path) }
        val engine = if (sudachi != null) {
            FfiEngine.openWithSudachi(store.path, HostEngineOptions(frequency = HostFrequency.Off), sudachi)
        } else {
            FfiEngine.open(store.path, HostEngineOptions(frequency = HostFrequency.Off))
        }
        val session = engine.session()
        val t2 = SystemClock.elapsedRealtimeNanos()

        val cancel = FfiCancellation()
        try {
            val res = session.resolve(
                ResolveRequest(
                    schemaVersion = 2u,
                    requestId = 1uL,
                    text = "🍣食べました",
                    position = 2u,
                    unit = CoordinateUnit.UTF16_CODE_UNITS,
                ),
                cancel,
            )
            val loaded = session.loadSelected(
                LoadSelectedRequest(
                    schemaVersion = 2u,
                    requestId = 2uL,
                    resolutionId = res.resolutionId,
                    wordIds = res.words.map { it.id },
                ),
                cancel,
            )
            session.releaseResolution(res.resolutionId)
            val t3 = SystemClock.elapsedRealtimeNanos()
            check(loaded.words.isNotEmpty())

            val payload =
                """{"process_start_to_test_ns":${testEntryNs - processStartNs},""" +
                    """"library_load_ns":${t1 - t0},""" +
                    """"engine_open_ns":${t2 - t1},""" +
                    """"first_lookup_ns":${t3 - t2},""" +
                    """"total_cold_ns":${t3 - processStartNs},""" +
                    """"analyzer_enabled":${sudachi != null}}"""
            Log.i("TachibanaColdStart", "COLD_START_SAMPLE=$payload")
            val bundle = Bundle().apply { putString("cold_start_sample", payload) }
            InstrumentationRegistry.getInstrumentation().sendStatus(0, bundle)
        } finally {
            cancel.close()
            session.close()
            engine.close()
            sudachi?.close()
        }
    }

    private fun coldStoreDir(): File = File(
        InstrumentationRegistry.getInstrumentation().targetContext.noBackupFilesDir,
        "tachibana-cold-start-store",
    )
}
