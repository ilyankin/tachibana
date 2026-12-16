package io.github.ilyankin.bench.panama

import java.io.ByteArrayOutputStream
import java.io.Closeable
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import uniffi.tachibana.ContextPolicies
import uniffi.tachibana.CoordinateUnit
import uniffi.tachibana.FormOfOptions
import uniffi.tachibana.JapaneseLookupOptions
import uniffi.tachibana.JapaneseRanking
import uniffi.tachibana.LoadSelectedRequest
import uniffi.tachibana.LoadSelectedResponse
import uniffi.tachibana.MorphologyGroups
import uniffi.tachibana.NormalizationOptions
import uniffi.tachibana.ResolveRequest
import uniffi.tachibana.ResolveResponse
import uniffi.tachibana.SelectedWord
import uniffi.tachibana.TransformationRanking
import uniffi.tachibana_ffi.FfiCancellation
import uniffi.tachibana_ffi.FfiSession

/**
 * Equivalent Kotlin suspend facade over PanamaPort Java FFM bindings, mirroring
 * `TachibanaSession` + `NativeCall` cancellation and undelivered-handle cleanup semantics.
 */
class PanamaResolutionHandle(
    private val session: PanamaSession,
    private val response: ResolveResponse,
) : Closeable {
    private val closed = AtomicBoolean(false)

    val words: List<SelectedWord> get() = response.words()

    suspend fun loadWords(selected: List<SelectedWord>): LoadSelectedResponse {
        check(!closed.get()) { "PanamaResolutionHandle already closed" }
        return session.loadSelected(
            response.resolutionId(),
            selected.map { it.id() },
        )
    }

    override fun close() {
        if (closed.compareAndSet(false, true)) {
            session.releaseResolutionSync(response.resolutionId())
        }
    }
}

class PanamaSession(
    private val ffi: FfiSession,
    private val dispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val nextRequestId: AtomicLong = AtomicLong(1L),
) : Closeable {
    private val closed = AtomicBoolean(false)

    fun nextId(): Long = nextRequestId.getAndIncrement()

    suspend fun resolve(text: String, position: Int): PanamaResolutionHandle {
        val reqId = nextId()
        val cancel = FfiCancellation()
        return try {
            runCancellable(
                dispatcher = dispatcher,
                onCancel = { cancel.cancel() },
                onUndelivered = { handle -> handle.close() },
            ) {
                val resp = ffi.resolve(
                    ResolveRequest(
                        2,
                        reqId,
                        text,
                        position,
                        CoordinateUnit.UTF16_CODE_UNITS,
                        null,
                        null,
                        emptyList(),
                    ),
                    cancel,
                )
                PanamaResolutionHandle(this, resp)
            }
        } finally {
            cancel.close()
        }
    }

    internal suspend fun loadSelected(
        resolutionId: uniffi.tachibana.ResolutionId,
        wordIds: List<uniffi.tachibana.SelectedWordId>,
    ): LoadSelectedResponse {
        val reqId = nextId()
        val cancel = FfiCancellation()
        return try {
            runCancellable(
                dispatcher = dispatcher,
                onCancel = { cancel.cancel() },
                onUndelivered = null,
            ) {
                ffi.loadSelected(
                    LoadSelectedRequest(2, reqId, resolutionId, wordIds),
                    cancel,
                )
            }
        } finally {
            cancel.close()
        }
    }

    internal fun releaseResolutionSync(id: uniffi.tachibana.ResolutionId) {
        if (!closed.get()) {
            ffi.releaseResolution(id)
        }
    }

    override fun close() {
        if (closed.compareAndSet(false, true)) {
            ffi.close()
        }
    }
}

private suspend fun <T> runCancellable(
    dispatcher: CoroutineDispatcher,
    onCancel: () -> Unit,
    onUndelivered: ((T) -> Unit)?,
    block: () -> T,
): T = suspendCancellableCoroutine { cont ->
    val cancelled = AtomicBoolean(false)
    cont.invokeOnCancellation {
        if (cancelled.compareAndSet(false, true)) {
            onCancel()
        }
    }
    CoroutineScope(dispatcher).launch(start = CoroutineStart.DEFAULT) {
        if (cancelled.get() || !cont.isActive) return@launch
        val result = try {
            Result.success(block())
        } catch (t: Throwable) {
            Result.failure(t)
        }
        result.fold(
            onSuccess = { value ->
                if (cancelled.get() || !cont.isActive) {
                    onUndelivered?.invoke(value)
                } else {
                    cont.resume(value) { _, v, _ -> onUndelivered?.invoke(v) }
                }
            },
            onFailure = { err ->
                if (cont.isActive) {
                    cont.resumeWith(Result.failure(if (cancelled.get()) CancellationException("cancelled") else err))
                }
            },
        )
    }
}

object PanamaFixtureData {
    const val RESOURCE_PATH = "styles.css"
    const val RESOURCE_TEXT = ".entry { color: #111; line-height: 1.5; }"
    const val RESOURCE_SHA256 = "7aada6540f170eb93e9429bd57b535bacb277415e990e62a5cddac2574721ecd"
    const val LARGE_ARTICLE_COUNT = 16
    const val LARGE_ARTICLE_REPEAT = 256

    fun sha256Hex(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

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
