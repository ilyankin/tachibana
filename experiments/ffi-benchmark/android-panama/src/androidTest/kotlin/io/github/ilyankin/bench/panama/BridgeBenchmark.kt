package io.github.ilyankin.bench.panama

import android.os.Bundle
import android.os.Process
import android.os.SystemClock
import android.util.Log
import androidx.benchmark.junit4.BenchmarkRule
import androidx.benchmark.junit4.measureRepeated
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.ExecutorCoroutineDispatcher
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.AfterClass
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.tachibana.AnalyzeTextRequest
import uniffi.tachibana.ContractErrorCode
import uniffi.tachibana.CoordinateUnit
import uniffi.tachibana.GlossaryItem
import uniffi.tachibana.HostEngineOptions
import uniffi.tachibana.HostFrequency
import uniffi.tachibana.ImportRequest
import uniffi.tachibana.JapaneseLookupAtRequest
import uniffi.tachibana.LoadSelectedRequest
import uniffi.tachibana.MetadataRequest
import uniffi.tachibana.ResolveRequest
import uniffi.tachibana.ResourceRequest
import uniffi.tachibana.TagsRequest
import uniffi.tachibana.TermKey
import uniffi.tachibana.TermMetaRequest
import uniffi.tachibana_ffi.FfiCancellation
import uniffi.tachibana_ffi.FfiCatalog
import uniffi.tachibana_ffi.FfiEngine
import uniffi.tachibana_ffi.FfiException
import uniffi.tachibana_ffi.FfiImportJob
import uniffi.tachibana_ffi.FfiSession
import uniffi.tachibana_ffi.FfiSudachi
import uniffi.tachibana_ffi.TachibanaFfi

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

private fun hashGlossary(items: List<GlossaryItem>): String {
    val repr = items.joinToString("\n") { item ->
        when (item) {
            is GlossaryItem.Text -> "T:${item.text()}"
            is GlossaryItem.StructuredContent -> "S:${item.rawJson()}"
            is GlossaryItem.Image -> "I:${item.path()}:${item.rawJson()}"
            is GlossaryItem.FormOf -> "F:${item.term()}:${item.rules().joinToString(",")}"
            else -> "U"
        }
    }
    return PanamaFixtureData.sha256Hex(repr.encodeToByteArray())
}

@RunWith(AndroidJUnit4::class)
class BridgeParityTest {
    @Test
    fun verifyPackagedReaderParity() = runBlocking {
        val target = InstrumentationRegistry.getInstrumentation().targetContext
        val tamperSpan = InstrumentationRegistry.getArguments().getString("tamperSpan") == "true"
        val storeDir = File(target.cacheDir, "panama-parity-${UUID.randomUUID()}")
        val sudachiFile = prepareOptionalSudachi()
        try {
            // Confirm PanamaPort namespace is active at runtime (not java.lang.foreign).
            val arenaClass = Class.forName("com.v7878.foreign.Arena")
            check(arenaClass.name == "com.v7878.foreign.Arena")
            check(TachibanaFfi.contractSchemaVersion() == 2) { "unexpected contractSchemaVersion" }

            val snapshotId = FfiCatalog.open(storeDir.path).use { catalog ->
                FfiImportJob().use { job ->
                    catalog.importBytes(PanamaFixtureData.buildBenchmarkZip(), ImportRequest(null), job).snapshotId()
                }
            }
            val sudachi = sudachiFile?.let { FfiSudachi.open(it.path) }
            val engine = if (sudachi != null) {
                FfiEngine.openWithSudachi(storeDir.path, HostEngineOptions(HostFrequency.Off()), sudachi)
            } else {
                FfiEngine.open(storeDir.path, HostEngineOptions(HostFrequency.Off()))
            }
            val session = engine.session()
            val cancel = FfiCancellation()
            try {
                check(session.hasContextAnalyzer() == (sudachi != null))

                data class Tap(
                    val id: String,
                    val text: String,
                    val pos: Int,
                    val expUtf8: Int,
                    val expUtf16: Int,
                    val hlUtf8: Pair<Int, Int>?,
                    val hlUtf16: Pair<Int, Int>?,
                    val expTerm: String?,
                    val expSha: String?,
                    val expLastSha: String? = null,
                    val expArticles: Int? = null,
                    val expOutcome: String = "Found",
                )

                val taps = listOf(
                    Tap("emoji_verb", "🍣食べました", 2, 4, 2, 4 to 19, 2 to 7, "食べる",
                        "64a40f89ae79791edcdeab08af254521fcc89ba44e06d13aa843d2a017456b81", expArticles = 1),
                    Tap("sentence_verb", "昨日、食べました。", 3, 9, 3, 9 to 24, 3 to 8, "食べる",
                        "64a40f89ae79791edcdeab08af254521fcc89ba44e06d13aa843d2a017456b81", expArticles = 1),
                    Tap("multi_reading", "🍡生", 2, 4, 2, 4 to 7, 2 to 3, "生",
                        "25e103c0b3ea8d76e36a5d0d7ada7748ba71d796d75fe16d0b85774b9ce38759", expArticles = 1),
                    Tap("large_articles", "猫", 0, 0, 0, 0 to 3, 0 to 1, "猫",
                        "f29febf00abfa4eb73c8b03166f1edf74c449719edbc7b6fa68794b4f11890a7",
                        "3478ff8fc0fb8aa026b3f05579a653956203d87a63945f474da2d68e87bb26e0", expArticles = 16),
                    Tap("empty_emoji", "🛸", 0, 0, 0, null, null, null, null, expOutcome = "NoMatch"),
                )

                for ((idx, tap) in taps.withIndex()) {
                    val req = ResolveRequest(2, (idx + 1).toLong(), tap.text, tap.pos, CoordinateUnit.UTF16_CODE_UNITS, null, null, emptyList())
                    val resolved = session.resolve(req, cancel)
                    try {
                        val dec = resolved.decision()
                        check(dec.outcome() == tap.expOutcome) { "${tap.id}: outcome mismatch" }
                        check(dec.resolvedPosition().utf8() == tap.expUtf8 && dec.resolvedPosition().utf16() == tap.expUtf16) {
                            "${tap.id}: resolvedPosition mismatch"
                        }
                        val hl = dec.highlight()
                        if (tap.hlUtf8 == null) {
                            check(hl == null) { "${tap.id}: expected null highlight" }
                        } else {
                            check(hl != null) { "${tap.id}: missing highlight" }
                            val actualUtf16End = if (tamperSpan && idx == 0) hl.utf16().end() + 1 else hl.utf16().end()
                            if (hl.utf8().start() != tap.hlUtf8.first || hl.utf8().end() != tap.hlUtf8.second ||
                                hl.utf16().start() != tap.hlUtf16!!.first || actualUtf16End != tap.hlUtf16.second
                            ) {
                                throw AssertionError(
                                    "${tap.id} span mismatch: got utf16=[${hl.utf16().start()}, $actualUtf16End), " +
                                        "expected [${tap.hlUtf16!!.first}, ${tap.hlUtf16.second})",
                                )
                            }
                        }
                        val loaded = session.loadSelected(
                            LoadSelectedRequest(2, 100L + idx, resolved.resolutionId(), resolved.words().map { it.id() }),
                            cancel,
                        )
                        val eager = session.lookupWords(req, cancel)
                        check(loaded.decision() == eager.decision()) { "${tap.id}: lazy vs eager decision mismatch" }
                        check(loaded.words().map { it.details() } == eager.words()) { "${tap.id}: lazy vs eager words mismatch" }

                        if (tap.expTerm != null) {
                            val w = eager.words().first()
                            check(w.term() == tap.expTerm) { "${tap.id}: term mismatch" }
                            val articles = w.sections().flatMap { it.articles() }
                            tap.expArticles?.let { check(articles.size == it) { "${tap.id}: article count mismatch" } }
                            tap.expSha?.let { check(hashGlossary(articles.first().glossary()) == it) { "${tap.id}: first article sha mismatch" } }
                            tap.expLastSha?.let { check(hashGlossary(articles.last().glossary()) == it) { "${tap.id}: last article sha mismatch" } }
                        }
                    } finally {
                        session.releaseResolution(resolved.resolutionId())
                    }
                }

                // Resource, tags, termMeta, analyzeText, lookupJapaneseAt
                val resource = session.loadResource(ResourceRequest(700L, snapshotId, PanamaFixtureData.RESOURCE_PATH))
                check(PanamaFixtureData.sha256Hex(resource.bytes()!!) == PanamaFixtureData.RESOURCE_SHA256)
                val tags = session.tags(TagsRequest(701L, snapshotId))
                check(tags.tags().map { it.name() }.sorted() == listOf("n", "v1"))
                val meta = session.termMeta(TermMetaRequest(702L, listOf(TermKey("食べる", "たべる"), TermKey("猫", "ねこ"))))
                check(meta.items().size == 2)
                val analyzed = session.analyzeText(AnalyzeTextRequest(703L, "🍣食べました"))
                check(analyzed.requestId() == 703L)
                val jpAt = session.lookupJapaneseAt(
                    JapaneseLookupAtRequest(
                        704L, "🍣食べました", 2, CoordinateUnit.UTF16_CODE_UNITS,
                        PanamaFixtureData.defaultJapaneseLookupOptions(),
                    ),
                )
                check(jpAt.hits().isNotEmpty())

                // Typed errors: StaleResolution, Cancelled, InvalidId
                val req0 = ResolveRequest(2, 900L, "🍣食べました", 2, CoordinateUnit.UTF16_CODE_UNITS, null, null, emptyList())
                val staleId = session.resolve(req0, cancel).resolutionId()
                session.releaseResolution(staleId)
                try {
                    session.loadSelected(LoadSelectedRequest(2, 950L, staleId, emptyList()), cancel)
                    error("expected StaleResolution")
                } catch (e: FfiException.Host) {
                    check(e.code() == ContractErrorCode.STALE_RESOLUTION && e.requestId() == 950L)
                }

                FfiCancellation().use { c ->
                    c.cancel()
                    try {
                        session.resolve(ResolveRequest(2, 951L, "🍣食べました", 2, CoordinateUnit.UTF16_CODE_UNITS, null, null, emptyList()), c)
                        error("expected Cancelled")
                    } catch (e: FfiException.Host) {
                        check(e.code() == ContractErrorCode.CANCELLED && e.requestId() == 951L)
                    }
                }

                try {
                    session.metadata(MetadataRequest(952L, "nonexistent-snapshot"))
                    error("expected InvalidId")
                } catch (e: FfiException.Host) {
                    check(e.code() == ContractErrorCode.INVALID_ID && e.requestId() == 952L)
                }

                // Task 2-3 replay: sibling session ID isolation + 32 cancelled undelivered resolutions + 33rd succeeds.
                val sharedCounter = AtomicLong(1L)
                val worker = Executors.newSingleThreadExecutor()
                val disp = worker.asCoroutineDispatcher()
                try {
                    PanamaSession(engine.session(), disp, sharedCounter).use { s1 ->
                        PanamaSession(engine.session(), disp, sharedCounter).use { s2 ->
                            check(s1.nextId() != s2.nextId())
                            repeat(32) {
                                val gate = CountDownLatch(1)
                                worker.submit { gate.await(5, TimeUnit.SECONDS) }
                                val job = launch(start = CoroutineStart.UNDISPATCHED) {
                                    s1.resolve("🍣食べました", 2).use { error("cancelled result delivered") }
                                }
                                job.cancelAndJoin()
                                gate.countDown()
                                val barrier = CountDownLatch(1)
                                worker.submit { barrier.countDown() }
                                check(barrier.await(5, TimeUnit.SECONDS))
                            }
                            s1.resolve("🍣食べました", 2).use { h33 ->
                                check(h33.loadWords(h33.words).words().isNotEmpty())
                            }
                        }
                    }
                } finally {
                    disp.close()
                    worker.shutdownNow()
                }
            } finally {
                cancel.close()
                session.close()
                engine.close()
                sudachi?.close()
            }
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
        var reqId = 1L
        val cancel = FfiCancellation()
        try {
            benchmarkRule.measureRepeated {
                val res = ffiSession.resolve(
                    ResolveRequest(2, reqId++, TAP_TEXT, TAP_POS, CoordinateUnit.UTF16_CODE_UNITS, null, null, emptyList()),
                    cancel,
                )
                runWithMeasurementDisabled {
                    check(res.words().isNotEmpty())
                    ffiSession.releaseResolution(res.resolutionId())
                }
            }
        } finally {
            cancel.close()
        }
    }

    @Test
    fun ffiLoadSelected() {
        var reqId = 10_000L
        val cancel = FfiCancellation()
        try {
            benchmarkRule.measureRepeated {
                val prepared = runWithMeasurementDisabled {
                    ffiSession.resolve(
                        ResolveRequest(2, reqId++, TAP_TEXT, TAP_POS, CoordinateUnit.UTF16_CODE_UNITS, null, null, emptyList()),
                        cancel,
                    )
                }
                val loaded = ffiSession.loadSelected(
                    LoadSelectedRequest(2, reqId++, prepared.resolutionId(), prepared.words().map { it.id() }),
                    cancel,
                )
                runWithMeasurementDisabled {
                    check(loaded.words().isNotEmpty())
                    ffiSession.releaseResolution(prepared.resolutionId())
                }
            }
        } finally {
            cancel.close()
        }
    }

    @Test
    fun ffiLookupWords() {
        var reqId = 20_000L
        val cancel = FfiCancellation()
        try {
            benchmarkRule.measureRepeated {
                val out = ffiSession.lookupWords(
                    ResolveRequest(2, reqId++, TAP_TEXT, TAP_POS, CoordinateUnit.UTF16_CODE_UNITS, null, null, emptyList()),
                    cancel,
                )
                runWithMeasurementDisabled { check(out.words().isNotEmpty()) }
            }
        } finally {
            cancel.close()
        }
    }

    @Test
    fun ffiLookupJapaneseAt() {
        var reqId = 30_000L
        val options = PanamaFixtureData.defaultJapaneseLookupOptions()
        benchmarkRule.measureRepeated {
            val out = ffiSession.lookupJapaneseAt(
                JapaneseLookupAtRequest(reqId++, TAP_TEXT, TAP_POS, CoordinateUnit.UTF16_CODE_UNITS, options),
            )
            runWithMeasurementDisabled { check(out.hits().isNotEmpty()) }
        }
    }

    @Test
    fun ffiAnalyzeText() {
        var reqId = 40_000L
        benchmarkRule.measureRepeated {
            val out = ffiSession.analyzeText(AnalyzeTextRequest(reqId++, TAP_TEXT))
            runWithMeasurementDisabled { check(out.requestId() >= 40_000L) }
        }
    }

    @Test
    fun ffiTermMeta() {
        var reqId = 50_000L
        val keys = listOf(TermKey("食べる", "たべる"), TermKey("猫", "ねこ"))
        benchmarkRule.measureRepeated {
            val out = ffiSession.termMeta(TermMetaRequest(reqId++, keys))
            runWithMeasurementDisabled { check(out.items().size == 2) }
        }
    }

    @Test
    fun ffiLoadResource() {
        var reqId = 60_000L
        benchmarkRule.measureRepeated {
            val out = ffiSession.loadResource(ResourceRequest(reqId++, snapshotId, PanamaFixtureData.RESOURCE_PATH))
            runWithMeasurementDisabled { check(out.bytes() != null) }
        }
    }

    @Test
    fun publicTapEndToEnd() {
        benchmarkRule.measureRepeated {
            runBlocking {
                publicSession.resolve(TAP_TEXT, TAP_POS).use { handle ->
                    val loaded = handle.loadWords(handle.words)
                    check(loaded.words().isNotEmpty())
                }
            }
        }
    }

    @Test
    fun publicEmptyTapCleanup() {
        benchmarkRule.measureRepeated {
            runBlocking {
                publicSession.resolve("🛸", 0).use { handle ->
                    check(handle.words.isEmpty())
                }
            }
        }
    }

    companion object {
        private const val TAP_TEXT = "🍣食べました"
        private const val TAP_POS = 2

        private lateinit var storeDir: File
        private lateinit var snapshotId: String
        private var ffiSudachi: FfiSudachi? = null
        private lateinit var ffiEngine: FfiEngine
        private lateinit var ffiSession: FfiSession
        private lateinit var publicSession: PanamaSession
        private lateinit var worker: ExecutorService
        private lateinit var dispatcher: ExecutorCoroutineDispatcher

        @JvmStatic
        @BeforeClass
        fun setUpClass() {
            val args = InstrumentationRegistry.getArguments()
            val threads = args.getString("dispatcherThreads")?.toIntOrNull()?.coerceAtLeast(1) ?: 1
            worker = Executors.newFixedThreadPool(threads)
            dispatcher = worker.asCoroutineDispatcher()

            val target = InstrumentationRegistry.getInstrumentation().targetContext
            storeDir = File(target.cacheDir, "panama-bench-store-${UUID.randomUUID()}")
            snapshotId = FfiCatalog.open(storeDir.path).use { catalog ->
                FfiImportJob().use { job ->
                    catalog.importBytes(PanamaFixtureData.buildBenchmarkZip(), ImportRequest(null), job).snapshotId()
                }
            }
            val sudachiFile = prepareOptionalSudachi()
            val opts = HostEngineOptions(HostFrequency.Off())
            if (sudachiFile != null) {
                ffiSudachi = FfiSudachi.open(sudachiFile.path)
                ffiEngine = FfiEngine.openWithSudachi(storeDir.path, opts, ffiSudachi!!)
            } else {
                ffiEngine = FfiEngine.open(storeDir.path, opts)
            }
            ffiSession = ffiEngine.session()
            publicSession = PanamaSession(ffiEngine.session(), dispatcher)
        }

        @JvmStatic
        @AfterClass
        fun tearDownClass() {
            publicSession.close()
            ffiSession.close()
            ffiEngine.close()
            ffiSudachi?.close()
            dispatcher.close()
            worker.shutdownNow()
            storeDir.deleteRecursively()
        }
    }
}

@RunWith(AndroidJUnit4::class)
class BridgeColdStartTest {
    @Test
    fun prepareColdStartStore() {
        val store = coldStoreDir()
        store.deleteRecursively()
        FfiCatalog.open(store.path).use { catalog ->
            FfiImportJob().use { job ->
                catalog.importBytes(PanamaFixtureData.buildBenchmarkZip(), ImportRequest(null), job)
            }
        }
        prepareOptionalSudachi()
    }

    @Test
    fun coldStartSingleSample() {
        val processStartNs = Process.getStartElapsedRealtime() * 1_000_000L
        val testEntryNs = SystemClock.elapsedRealtimeNanos()
        val store = coldStoreDir()
        check(store.exists()) { "Run prepareColdStartStore before coldStartSingleSample" }

        val t0 = SystemClock.elapsedRealtimeNanos()
        val schema = TachibanaFfi.contractSchemaVersion()
        val t1 = SystemClock.elapsedRealtimeNanos()
        check(schema == 2)

        val sudachiFile = File(
            InstrumentationRegistry.getInstrumentation().targetContext.filesDir,
            "bench-system.dic",
        ).takeIf {
            InstrumentationRegistry.getArguments().getString("expectSudachi") == "true" && it.exists()
        }
        val sudachi = sudachiFile?.let { FfiSudachi.open(it.path) }
        val engine = if (sudachi != null) {
            FfiEngine.openWithSudachi(store.path, HostEngineOptions(HostFrequency.Off()), sudachi)
        } else {
            FfiEngine.open(store.path, HostEngineOptions(HostFrequency.Off()))
        }
        val session = engine.session()
        val t2 = SystemClock.elapsedRealtimeNanos()

        val cancel = FfiCancellation()
        try {
            val res = session.resolve(
                ResolveRequest(2, 1L, "🍣食べました", 2, CoordinateUnit.UTF16_CODE_UNITS, null, null, emptyList()),
                cancel,
            )
            val loaded = session.loadSelected(
                LoadSelectedRequest(2, 2L, res.resolutionId(), res.words().map { it.id() }),
                cancel,
            )
            session.releaseResolution(res.resolutionId())
            val t3 = SystemClock.elapsedRealtimeNanos()
            check(loaded.words().isNotEmpty())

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
