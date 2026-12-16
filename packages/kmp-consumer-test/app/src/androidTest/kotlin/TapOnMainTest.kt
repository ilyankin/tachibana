package io.github.ilyankin.consumer

import android.content.Intent
import android.content.pm.ApplicationInfo
import android.os.Build
import android.os.PowerManager
import android.os.Trace
import android.util.Log
import androidx.test.platform.app.InstrumentationRegistry
import io.github.ilyankin.tachibana.TachibanaCatalog
import io.github.ilyankin.tachibana.TachibanaEngine
import io.github.ilyankin.tachibana.TachibanaSession
import io.github.ilyankin.tachibana.benchmark.ParityTest
import java.io.File
import java.util.UUID
import kotlin.coroutines.CoroutineContext
import kotlin.random.Random
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test

/**
 * Wraps Dispatchers.Main to timestamp when a worker hands a continuation back (dispatch) and when the Main
 * Looper starts running it. The wrapper only sees continuations of the outer Main coroutine, which is the
 * resume the caller of the public suspend API experiences.
 */
private class TimedMain : CoroutineDispatcher() {
    private val main = Dispatchers.Main

    @Volatile
    var armed = false

    @Volatile
    var marks = false

    /** Queue delays of the dispatches seen while armed; mutated on the Main thread only. */
    val delaysNs = ArrayList<Long>()

    override fun isDispatchNeeded(context: CoroutineContext) = main.isDispatchNeeded(context)

    override fun dispatch(context: CoroutineContext, block: Runnable) {
        if (!armed) return main.dispatch(context, block)
        val posted = System.nanoTime()
        if (marks) {
            Trace.beginSection("workerDone")
            Trace.endSection()
        }
        main.dispatch(context, Runnable {
            delaysNs += System.nanoTime() - posted
            if (marks) Trace.beginSection("mainResume")
            try {
                block.run()
            } finally {
                if (marks) Trace.endSection()
            }
        })
    }
}

class TapOnMainTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val target = instrumentation.targetContext
    private lateinit var store: File
    private lateinit var engine: TachibanaEngine
    private lateinit var session: TachibanaSession
    private lateinit var activity: RenderActivity
    private val timedMain by lazy { TimedMain() }

    @Before
    fun setUp() {
        // Opt-in: the test needs an unminified app (-PappMinify=false) and a quiet device, so the default
        // connectedReleaseAndroidTest run must not execute it.
        assumeTrue(InstrumentationRegistry.getArguments().getString("tapOnMain") == "true")
        runBlocking { openFixture() }
        val intent = Intent()
            .setClassName(target.packageName, RenderActivity::class.java.name)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        activity = instrumentation.startActivitySync(intent) as RenderActivity
        instrumentation.waitForIdleSync()
    }

    private suspend fun openFixture() {
        store = File(target.cacheDir, "tap-main-${UUID.randomUUID()}")
        TachibanaCatalog.open(store.path).use { it.importBytes(ParityTest.buildBenchmarkZip()) }
        // Default dispatcher on purpose: this is what an app calling the SDK gets.
        engine = TachibanaEngine.open(store.path)
        session = engine.session()
    }

    @After
    fun tearDown() {
        if (!::activity.isInitialized) return
        instrumentation.runOnMainSync { activity.finish() }
        session.close()
        engine.close()
        store.deleteRecursively()
    }

    private suspend fun tapA(): Boolean = session.resolve(TEXT, POS).use { it.loadWords(it.words).words.isNotEmpty() }

    private suspend fun tapB(): Boolean = withContext(Dispatchers.IO) { tapA() }

    private fun setRendering(on: Boolean) {
        activity.renderView.rendering = on
    }

    private class Sample(
        val phase: String,
        val variant: String,
        val round: Int,
        val position: Int,
        val spacingMs: Long,
        val tapNs: Long,
        val delaysNs: List<Long>,
    )

    private suspend fun runTap(variant: String): Pair<Long, List<Long>> {
        timedMain.delaysNs.clear()
        val t0 = System.nanoTime()
        timedMain.armed = true
        val ok = if (variant == "A") tapA() else tapB()
        timedMain.armed = false
        val t1 = System.nanoTime()
        check(ok)
        return (t1 - t0) to ArrayList(timedMain.delaysNs)
    }

    private fun onMain(block: suspend CoroutineScope.() -> Unit) = runBlocking {
        CoroutineScope(timedMain).launch { block() }.join()
    }

    @Test
    fun tapsFromMain() {
        val seed = 83L
        val samples = ArrayList<Sample>()
        val meta = StringBuilder()
        for ((phase, rendering) in listOf("rendering" to true, "idle" to false)) {
            setRendering(true)
            onMain {
                // Warm both paths with frames running, then drop to the phase's UI state.
                repeat(40) { tapA(); tapB(); delay(30) }
            }
            setRendering(rendering)
            Thread.sleep(1000)
            val frames0 = activity.renderView.frames
            val rng = Random(seed)
            onMain {
                for (round in 0 until SAMPLES) {
                    // Alternate which variant goes first so slow drift hits both equally.
                    val order = if (round % 2 == 0) listOf("A", "B") else listOf("B", "A")
                    order.forEachIndexed { position, variant ->
                        val spacing = rng.nextLong(300, 501)
                        delay(spacing)
                        val (ns, delays) = runTap(variant)
                        samples += Sample(phase, variant, round, position, spacing, ns, delays)
                    }
                }
            }
            meta.append("phase=$phase draw_passes=${activity.renderView.frames - frames0};")
        }
        setRendering(true)
        write("taps-main.json", json(samples, meta.toString(), seed))
        assertTrue(samples.size == 4 * SAMPLES)
    }

    /** Not a measurement: 60 variant A taps with the UI rendering, bracketed by trace markers for Perfetto. */
    @Test
    fun traceVariantA() {
        setRendering(true)
        onMain { repeat(300) { tapA() } }
        Thread.sleep(500)
        val rng = Random(83)
        timedMain.marks = true
        onMain {
            for (i in 0 until 60) {
                delay(rng.nextLong(300, 501))
                Trace.beginAsyncSection("tapA", i)
                runTap("A")
                Trace.endAsyncSection("tapA", i)
            }
        }
        timedMain.marks = false
        Thread.sleep(500)
    }

    private fun json(samples: List<Sample>, meta: String, seed: Long): String {
        val pm = target.getSystemService(PowerManager::class.java)
        val rows = samples.joinToString(",\n") {
            """{"phase":"${it.phase}","variant":"${it.variant}","round":${it.round},"position":${it.position},""" +
                """"spacing_ms":${it.spacingMs},"tap_to_result_ns":${it.tapNs},""" +
                """"queue_delays_ns":${it.delaysNs}}"""
        }
        val debuggable = target.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
        return """{"seed":$seed,"samples_per_variant_per_phase":$SAMPLES,"meta":"$meta",""" +
            """"debuggable":$debuggable,"fingerprint":"${Build.FINGERPRINT}",""" +
            """"thermal_status_end":${pm.currentThermalStatus},"samples":[
$rows]}"""
    }

    private fun write(name: String, text: String) {
        val file = File(target.getExternalFilesDir(null)!!, name)
        file.writeText(text)
        Log.i("TapOnMain", "wrote ${file.path}")
    }

    private companion object {
        const val TEXT = "🍣食べました"
        const val POS = 2u
        const val SAMPLES = 100
    }
}
