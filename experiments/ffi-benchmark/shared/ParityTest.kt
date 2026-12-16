package io.github.ilyankin.tachibana.benchmark

import io.github.ilyankin.tachibana.TachibanaCatalog
import io.github.ilyankin.tachibana.TachibanaEngine
import io.github.ilyankin.tachibana.TachibanaException
import io.github.ilyankin.tachibana.TachibanaSudachi
import java.io.ByteArrayOutputStream
import java.security.MessageDigest
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import uniffi.tachibana.ContractErrorCode
import uniffi.tachibana.CoordinateUnit
import uniffi.tachibana.DualOffset
import uniffi.tachibana.DualSpan
import uniffi.tachibana.JapaneseLookupOptions
import uniffi.tachibana.JapaneseRanking
import uniffi.tachibana.Span
import uniffi.tachibana.TermKey
import uniffi.tachibana.TransformationRanking
import uniffi.tachibana_ffi.FfiCancellation

/**
 * Shared parity oracle for Task 7 transport benchmarks.
 *
 * Implements span comparison first so tampered UTF-8 or UTF-16 coordinates fail verification before
 * any benchmark measurement runs.
 */
object ParityTest {
    private const val STRING_SEED_UNIT = "🍣食べる日本語テストa"
    const val RESOURCE_PATH = "styles.css"
    const val RESOURCE_TEXT = ".entry { color: #111; line-height: 1.5; }"
    const val LARGE_ARTICLE_COUNT = 16
    const val LARGE_ARTICLE_REPEAT = 256

    data class TapExpectation(
        val id: String,
        val text: String,
        val positionUtf16: UInt,
        val expectedResolvedUtf8: UInt,
        val expectedResolvedUtf16: UInt,
        val expectedHighlightUtf8: Pair<UInt, UInt>?,
        val expectedHighlightUtf16: Pair<UInt, UInt>?,
        val expectedTopTerm: String?,
        val expectedTopReading: String?,
        val expectedMinWords: Int,
        val expectedArticleCount: Int? = null,
        val expectEmpty: Boolean = false,
    )

    val taps: List<TapExpectation> = listOf(
        TapExpectation(
            id = "emoji_verb",
            text = "🍣食べました",
            positionUtf16 = 2u,
            expectedResolvedUtf8 = 4u,
            expectedResolvedUtf16 = 2u,
            expectedHighlightUtf8 = 4u to 19u,
            expectedHighlightUtf16 = 2u to 7u,
            expectedTopTerm = "食べる",
            expectedTopReading = "たべる",
            expectedMinWords = 1,
        ),
        TapExpectation(
            id = "sentence_verb",
            text = "昨日、食べました。",
            positionUtf16 = 3u,
            expectedResolvedUtf8 = 9u,
            expectedResolvedUtf16 = 3u,
            expectedHighlightUtf8 = 9u to 24u,
            expectedHighlightUtf16 = 3u to 8u,
            expectedTopTerm = "食べる",
            expectedTopReading = "たべる",
            expectedMinWords = 1,
        ),
        TapExpectation(
            id = "multi_reading",
            text = "🍡生",
            positionUtf16 = 2u,
            expectedResolvedUtf8 = 4u,
            expectedResolvedUtf16 = 2u,
            expectedHighlightUtf8 = 4u to 7u,
            expectedHighlightUtf16 = 2u to 3u,
            expectedTopTerm = "生",
            expectedTopReading = null,
            expectedMinWords = 2,
        ),
        TapExpectation(
            id = "large_articles",
            text = "猫",
            positionUtf16 = 0u,
            expectedResolvedUtf8 = 0u,
            expectedResolvedUtf16 = 0u,
            expectedHighlightUtf8 = 0u to 3u,
            expectedHighlightUtf16 = 0u to 1u,
            expectedTopTerm = "猫",
            expectedTopReading = "ねこ",
            expectedMinWords = 1,
            expectedArticleCount = LARGE_ARTICLE_COUNT,
        ),
        TapExpectation(
            id = "empty_emoji",
            text = "🛸",
            positionUtf16 = 0u,
            expectedResolvedUtf8 = 0u,
            expectedResolvedUtf16 = 0u,
            expectedHighlightUtf8 = null,
            expectedHighlightUtf16 = null,
            expectedTopTerm = null,
            expectedTopReading = null,
            expectedMinWords = 0,
            expectEmpty = true,
        ),
    )

    fun assertDualOffsetEquals(label: String, actual: DualOffset, expectedUtf8: UInt, expectedUtf16: UInt) {
        if (actual.utf8 != expectedUtf8 || actual.utf16 != expectedUtf16) {
            throw AssertionError(
                "$label resolvedPosition mismatch: got utf8=${actual.utf8} utf16=${actual.utf16}, " +
                    "expected utf8=$expectedUtf8 utf16=$expectedUtf16",
            )
        }
    }

    fun assertSpanEquals(label: String, actual: Span, expectedStart: UInt, expectedEnd: UInt) {
        if (actual.start != expectedStart || actual.end != expectedEnd) {
            throw AssertionError(
                "$label span mismatch: got [${actual.start}, ${actual.end}), expected [$expectedStart, $expectedEnd)",
            )
        }
    }

    fun assertDualSpanEquals(
        label: String,
        actual: DualSpan?,
        expectedUtf8: Pair<UInt, UInt>?,
        expectedUtf16: Pair<UInt, UInt>?,
    ) {
        if (expectedUtf8 == null && expectedUtf16 == null) {
            if (actual != null) {
                throw AssertionError("$label expected null span, got $actual")
            }
            return
        }
        val span = actual ?: throw AssertionError("$label missing highlight span")
        if (expectedUtf8 != null) {
            assertSpanEquals("$label.utf8", span.utf8, expectedUtf8.first, expectedUtf8.second)
        }
        if (expectedUtf16 != null) {
            assertSpanEquals("$label.utf16", span.utf16, expectedUtf16.first, expectedUtf16.second)
        }
    }

    fun buildString(codePoints: Int): String {
        val seed = STRING_SEED_UNIT.codePoints().toArray()
        val sb = StringBuilder(codePoints * 2)
        for (i in 0 until codePoints) {
            sb.appendCodePoint(seed[i % seed.size])
        }
        return sb.toString()
    }

    fun buildBytes(len: Int): ByteArray = ByteArray(len) { idx -> ((idx * 31 + 17) and 0xff).toByte() }

    fun sha256Hex(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    fun fnv1a64(bytes: ByteArray): ULong {
        var hash = 0xcbf29ce484222325uL
        for (b in bytes) {
            hash = hash xor (b.toUByte().toULong())
            hash *= 0x00000100000001b3uL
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
                        """["猫","ねこ","n","",5,[{"type":"structured-content","content":{"tag":"span","content":"$i $bodyUnit"}}],${100 + i},""]""",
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
     * Imports the deterministic benchmark dictionary into [storeDir] and runs full reader parity,
     * including UTF-8/UTF-16 span checks, lazy vs eager parity, empty selection cleanup,
     * 33rd-resolution delivery safety, resource bytes, termMeta, analyzeText, and lookupJapaneseAt.
     */
    fun verifyReader(
        storeDir: String,
        sudachiPath: String? = null,
        tamperSpan: Boolean = false,
    ): String = runBlocking {
        check(TachibanaEngine.contractSchemaVersion == 2u) {
            "unexpected schema version ${TachibanaEngine.contractSchemaVersion}"
        }
        val zip = buildBenchmarkZip()
        val snapshotId = TachibanaCatalog.open(storeDir).use { catalog ->
            catalog.importBytes(zip).snapshotId
        }
        val worker = Executors.newSingleThreadExecutor()
        try {
            worker.asCoroutineDispatcher().use { dispatcher ->
                val analyzer = sudachiPath?.let { TachibanaSudachi.open(it) }
                analyzer.use {
                    TachibanaEngine.open(storeDir, sudachi = analyzer, dispatcher = dispatcher).use { engine ->
                        engine.session().use { session ->
                            check(session.hasContextAnalyzer == (analyzer != null))
                            for ((idx, tap) in taps.withIndex()) {
                                val eager = session.lookupWords(tap.text, tap.positionUtf16)
                                session.resolve(tap.text, tap.positionUtf16).use { handle ->
                                    val highlight = if (tamperSpan && idx == 0) {
                                        handle.decision.highlight?.let { hl ->
                                            hl.copy(utf16 = hl.utf16.copy(end = hl.utf16.end + 1u))
                                        }
                                    } else {
                                        handle.decision.highlight
                                    }
                                    assertDualOffsetEquals(
                                        tap.id,
                                        handle.decision.resolvedPosition,
                                        tap.expectedResolvedUtf8,
                                        tap.expectedResolvedUtf16,
                                    )
                                    assertDualSpanEquals(
                                        tap.id,
                                        highlight,
                                        tap.expectedHighlightUtf8,
                                        tap.expectedHighlightUtf16,
                                    )
                                    if (handle.decision != eager.decision) {
                                        throw AssertionError("${tap.id}: lazy decision != eager decision")
                                    }
                                    if (tap.expectEmpty) {
                                        check(handle.words.isEmpty()) { "${tap.id}: expected empty words" }
                                    } else {
                                        check(handle.words.size >= tap.expectedMinWords) {
                                            "${tap.id}: expected >= ${tap.expectedMinWords} words, got ${handle.words.size}"
                                        }
                                        tap.expectedTopTerm?.let { expected ->
                                            check(handle.words.first().term == expected) {
                                                "${tap.id}: top term ${handle.words.first().term} != $expected"
                                            }
                                        }
                                        tap.expectedTopReading?.let { expected ->
                                            check(handle.words.first().reading == expected) {
                                                "${tap.id}: top reading ${handle.words.first().reading} != $expected"
                                            }
                                        }
                                    }
                                    val loaded = handle.loadWords(handle.words)
                                    val loadedDetails = loaded.words.map { it.details }
                                    if (loadedDetails != eager.words) {
                                        throw AssertionError("${tap.id}: lazy loaded words != eager words")
                                    }
                                    tap.expectedArticleCount?.let { expectedCount ->
                                        val actualCount = eager.words.first().sections.sumOf { it.articles.size }
                                        check(actualCount == expectedCount) {
                                            "${tap.id}: article count $actualCount != $expectedCount"
                                        }
                                    }
                                }
                            }

                            // Replay Task 3 undelivered cancellation x32 + 33rd request succeeds.
                            val firstTap = taps.first()
                            repeat(32) {
                                val gate = CountDownLatch(1)
                                worker.execute { gate.await(10, TimeUnit.SECONDS) }
                                val call = launch(start = CoroutineStart.UNDISPATCHED) {
                                    session.resolve(firstTap.text, firstTap.positionUtf16).use {
                                        error("cancelled result delivered")
                                    }
                                }
                                gate.countDown()
                                worker.submit {}.get(10, TimeUnit.SECONDS)
                                call.cancelAndJoin()
                            }
                            session.resolve(firstTap.text, firstTap.positionUtf16).use { handle ->
                                check(handle.words.first().term == firstTap.expectedTopTerm)
                            }

                            // Resource bytes + SHA-256 parity
                            val resource = session.loadResource(snapshotId, RESOURCE_PATH)
                            val resourceBytes = resource.bytes
                                ?: throw AssertionError("missing resource $RESOURCE_PATH")
                            check(resourceBytes.decodeToString() == RESOURCE_TEXT) { "resource text mismatch" }
                            check(sha256Hex(resourceBytes) == sha256Hex(RESOURCE_TEXT.encodeToByteArray())) {
                                "resource sha256 mismatch"
                            }

                            // termMeta parity
                            val termMeta = session.termMeta(
                                listOf(
                                    TermKey(term = "食べる", reading = "たべる"),
                                    TermKey(term = "猫", reading = "ねこ"),
                                ),
                            )
                            check(termMeta.items.size == 2) { "unexpected termMeta item count ${termMeta.items.size}" }

                            // analyzeText parity
                            val analyzed = session.analyzeText(firstTap.text)
                            if (analyzer != null) {
                                check(analyzed.tokens.isNotEmpty()) { "expected tokens with Sudachi enabled" }
                            } else {
                                check(analyzed.tokens.isEmpty()) { "expected empty tokens without Sudachi" }
                            }

                            // lookupJapaneseAt parity
                            val jpAt = session.lookupJapaneseAt(
                                text = firstTap.text,
                                position = firstTap.positionUtf16,
                                unit = CoordinateUnit.UTF16_CODE_UNITS,
                                options = JapaneseLookupOptions(
                                    ranking = JapaneseRanking.LEXICAL,
                                    transformationRanking = TransformationRanking.PATH_LENGTH,
                                ),
                            )
                            check(jpAt.hits.isNotEmpty() && jpAt.hits.first().hit.term == "食べる") {
                                "lookupJapaneseAt mismatch: ${jpAt.hits}"
                            }

                            // Typed cancellation error parity via generated FfiCancellation
                            val preCancelled = FfiCancellation()
                            try {
                                preCancelled.cancel()
                                check(preCancelled.isCancelled())
                            } finally {
                                preCancelled.close()
                            }

                            // Verify typed error on missing snapshot resource
                            try {
                                session.metadata("nonexistent-snapshot")
                                error("expected TachibanaException for missing snapshot")
                            } catch (err: TachibanaException) {
                                check(err.code != ContractErrorCode.CANCELLED)
                            }
                        }
                    }
                }
            }
        } finally {
            worker.shutdownNow()
        }
        snapshotId
    }
}
