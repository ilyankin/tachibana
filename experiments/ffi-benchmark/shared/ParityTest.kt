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
import uniffi.tachibana.GlossaryItem
import uniffi.tachibana.HostEngineOptions
import uniffi.tachibana.HostFrequency
import uniffi.tachibana.JapaneseLookupOptions
import uniffi.tachibana.JapaneseRanking
import uniffi.tachibana.LoadSelectedRequest
import uniffi.tachibana.MetadataRequest
import uniffi.tachibana.ResolveRequest
import uniffi.tachibana.Span
import uniffi.tachibana.TermKey
import uniffi.tachibana.TransformationRanking
import uniffi.tachibana.WordDetails
import uniffi.tachibana_ffi.FfiCancellation
import uniffi.tachibana_ffi.FfiEngine
import uniffi.tachibana_ffi.FfiException

/**
 * Shared full-response parity oracle for Task 7 transport benchmarks.
 *
 * Implements span comparison first, then checks full ordering, article content SHA-256 hashes,
 * tags, byte hashes, empty selections, typed errors, and Tasks 2-3 cancellation/ownership replay
 * against the canonical Rust reference (`fixtures/rust-reference.json`).
 */
object ParityTest {
    private const val STRING_SEED_UNIT = "🍣食べる日本語テストa"
    const val RESOURCE_PATH = "styles.css"
    const val RESOURCE_TEXT = ".entry { color: #111; line-height: 1.5; }"
    const val RESOURCE_SHA256 = "7aada6540f170eb93e9429bd57b535bacb277415e990e62a5cddac2574721ecd"
    const val LARGE_ARTICLE_COUNT = 16
    const val LARGE_ARTICLE_REPEAT = 256

    // Canonical article content SHA-256 hashes pinned from `fixtures/rust-reference.json`.
    val EXPECTED_TABERU_SHA256 = "64a40f89ae79791edcdeab08af254521fcc89ba44e06d13aa843d2a017456b81"
    val EXPECTED_NAMA_SHA256 = "25e103c0b3ea8d76e36a5d0d7ada7748ba71d796d75fe16d0b85774b9ce38759"
    val EXPECTED_SEI_SHA256 = "3e12fe3dd7a218c8eb8e8387361ea49751269a7e0a778a7fc363628187e1373b"
    val EXPECTED_NEKO_FIRST_SHA256 = "f29febf00abfa4eb73c8b03166f1edf74c449719edbc7b6fa68794b4f11890a7"
    val EXPECTED_NEKO_LAST_SHA256 = "3478ff8fc0fb8aa026b3f05579a653956203d87a63945f474da2d68e87bb26e0"

    data class CanonicalSpan(
        val utf8Start: UInt,
        val utf8End: UInt,
        val utf16Start: UInt,
        val utf16End: UInt,
    )

    data class CanonicalArticle(
        val contentSha256: String,
        val tags: List<String>,
    )

    data class CanonicalWord(
        val term: String,
        val reading: String,
        val matchedSpan: CanonicalSpan,
        val articles: List<CanonicalArticle>,
    )

    data class CanonicalTap(
        val id: String,
        val outcome: String,
        val contextStatus: String,
        val limitsReached: List<String>,
        val resolvedUtf8: UInt,
        val resolvedUtf16: UInt,
        val highlight: CanonicalSpan?,
        val words: List<CanonicalWord>,
    )

    data class CanonicalTag(
        val name: String,
        val category: String,
        val order: Long,
        val notes: String,
        val score: Long,
    )

    data class CanonicalTypedErrors(
        val staleResolutionCode: String,
        val staleResolutionRequestId: ULong?,
        val cancelledCode: String,
        val cancelledRequestId: ULong?,
        val missingSnapshotCode: String,
        val missingSnapshotRequestId: ULong?,
    )

    /** Normalized response snapshot with only opaque handle/snapshot IDs stripped after ownership checks. */
    data class CanonicalSnapshot(
        val analyzerEnabled: Boolean,
        val taps: Map<String, CanonicalTap>,
        val tags: List<CanonicalTag>,
        val resourceSha256: String,
        val resourceByteLen: Int,
        val termMetaItemCount: Int,
        val analyzeTokenCount: Int,
        val lookupJapaneseAtTerms: List<String>,
        val typedErrors: CanonicalTypedErrors,
    )

    data class TapExpectation(
        val id: String,
        val text: String,
        val positionUtf16: UInt,
        val expectedOutcome: String,
        val expectedResolvedUtf8: UInt,
        val expectedResolvedUtf16: UInt,
        val expectedHighlightUtf8: Pair<UInt, UInt>?,
        val expectedHighlightUtf16: Pair<UInt, UInt>?,
        val expectedTopTerm: String?,
        val expectedTopReading: String?,
        val expectedMinWords: Int,
        val expectedArticleCount: Int? = null,
        val expectedFirstArticleSha256: String? = null,
        val expectedLastArticleSha256: String? = null,
        val expectedFirstArticleTags: List<String>? = null,
        val expectEmpty: Boolean = false,
    )

    val taps: List<TapExpectation> = listOf(
        TapExpectation(
            id = "emoji_verb",
            text = "🍣食べました",
            positionUtf16 = 2u,
            expectedOutcome = "Found",
            expectedResolvedUtf8 = 4u,
            expectedResolvedUtf16 = 2u,
            expectedHighlightUtf8 = 4u to 19u,
            expectedHighlightUtf16 = 2u to 7u,
            expectedTopTerm = "食べる",
            expectedTopReading = "たべる",
            expectedMinWords = 1,
            expectedArticleCount = 1,
            expectedFirstArticleSha256 = EXPECTED_TABERU_SHA256,
            expectedFirstArticleTags = listOf("v1"),
        ),
        TapExpectation(
            id = "sentence_verb",
            text = "昨日、食べました。",
            positionUtf16 = 3u,
            expectedOutcome = "Found",
            expectedResolvedUtf8 = 9u,
            expectedResolvedUtf16 = 3u,
            expectedHighlightUtf8 = 9u to 24u,
            expectedHighlightUtf16 = 3u to 8u,
            expectedTopTerm = "食べる",
            expectedTopReading = "たべる",
            expectedMinWords = 1,
            expectedArticleCount = 1,
            expectedFirstArticleSha256 = EXPECTED_TABERU_SHA256,
            expectedFirstArticleTags = listOf("v1"),
        ),
        TapExpectation(
            id = "multi_reading",
            text = "🍡生",
            positionUtf16 = 2u,
            expectedOutcome = "Found",
            expectedResolvedUtf8 = 4u,
            expectedResolvedUtf16 = 2u,
            expectedHighlightUtf8 = 4u to 7u,
            expectedHighlightUtf16 = 2u to 3u,
            expectedTopTerm = "生",
            expectedTopReading = "なま",
            expectedMinWords = 2,
            expectedArticleCount = 1,
            expectedFirstArticleSha256 = EXPECTED_NAMA_SHA256,
            expectedFirstArticleTags = listOf("n"),
        ),
        TapExpectation(
            id = "large_articles",
            text = "猫",
            positionUtf16 = 0u,
            expectedOutcome = "Found",
            expectedResolvedUtf8 = 0u,
            expectedResolvedUtf16 = 0u,
            expectedHighlightUtf8 = 0u to 3u,
            expectedHighlightUtf16 = 0u to 1u,
            expectedTopTerm = "猫",
            expectedTopReading = "ねこ",
            expectedMinWords = 1,
            expectedArticleCount = LARGE_ARTICLE_COUNT,
            expectedFirstArticleSha256 = EXPECTED_NEKO_FIRST_SHA256,
            expectedLastArticleSha256 = EXPECTED_NEKO_LAST_SHA256,
            expectedFirstArticleTags = listOf("n"),
        ),
        TapExpectation(
            id = "empty_emoji",
            text = "🛸",
            positionUtf16 = 0u,
            expectedOutcome = "NoMatch",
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

    val expectedTags: List<CanonicalTag> = listOf(
        CanonicalTag("v1", "partOfSpeech", 1L, "Ichidan verb", 0L),
        CanonicalTag("n", "partOfSpeech", 2L, "Noun", 0L),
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

    /** Verifies a transport-agnostic [CanonicalSnapshot] against the pinned Rust reference. */
    fun verifyCanonicalSnapshot(snapshot: CanonicalSnapshot) {
        for (tap in taps) {
            val actual = snapshot.taps[tap.id]
                ?: throw AssertionError("missing tap '${tap.id}' in canonical snapshot")
            if (actual.outcome != tap.expectedOutcome) {
                throw AssertionError("${tap.id}: outcome ${actual.outcome} != ${tap.expectedOutcome}")
            }
            if (actual.resolvedUtf8 != tap.expectedResolvedUtf8 || actual.resolvedUtf16 != tap.expectedResolvedUtf16) {
                throw AssertionError(
                    "${tap.id}: resolved position (${actual.resolvedUtf8}, ${actual.resolvedUtf16}) != " +
                        "(${tap.expectedResolvedUtf8}, ${tap.expectedResolvedUtf16})",
                )
            }
            val expectedHl = if (tap.expectedHighlightUtf8 != null && tap.expectedHighlightUtf16 != null) {
                CanonicalSpan(
                    tap.expectedHighlightUtf8.first,
                    tap.expectedHighlightUtf8.second,
                    tap.expectedHighlightUtf16.first,
                    tap.expectedHighlightUtf16.second,
                )
            } else {
                null
            }
            if (actual.highlight != expectedHl) {
                throw AssertionError("${tap.id}: highlight ${actual.highlight} != $expectedHl")
            }
            if (tap.expectEmpty) {
                if (actual.words.isNotEmpty()) {
                    throw AssertionError("${tap.id}: expected empty words, got ${actual.words.size}")
                }
            } else {
                if (actual.words.size < tap.expectedMinWords) {
                    throw AssertionError("${tap.id}: word count ${actual.words.size} < ${tap.expectedMinWords}")
                }
                val first = actual.words.first()
                tap.expectedTopTerm?.let { expected ->
                    if (first.term != expected) throw AssertionError("${tap.id}: term ${first.term} != $expected")
                }
                tap.expectedTopReading?.let { expected ->
                    if (first.reading != expected) {
                        throw AssertionError("${tap.id}: reading ${first.reading} != $expected")
                    }
                }
                if (expectedHl != null && first.matchedSpan != expectedHl) {
                    throw AssertionError("${tap.id}: word matchedSpan ${first.matchedSpan} != $expectedHl")
                }
                tap.expectedArticleCount?.let { expected ->
                    if (first.articles.size != expected) {
                        throw AssertionError("${tap.id}: article count ${first.articles.size} != $expected")
                    }
                }
                tap.expectedFirstArticleSha256?.let { expected ->
                    val actualSha = first.articles.first().contentSha256
                    if (actualSha != expected) {
                        throw AssertionError("${tap.id}: first article sha256 $actualSha != $expected")
                    }
                }
                tap.expectedLastArticleSha256?.let { expected ->
                    val actualSha = first.articles.last().contentSha256
                    if (actualSha != expected) {
                        throw AssertionError("${tap.id}: last article sha256 $actualSha != $expected")
                    }
                }
                tap.expectedFirstArticleTags?.let { expected ->
                    val actualTags = first.articles.first().tags
                    if (actualTags != expected) {
                        throw AssertionError("${tap.id}: first article tags $actualTags != $expected")
                    }
                }
                if (tap.id == "multi_reading") {
                    val second = actual.words[1]
                    if (second.term != "生" || second.reading != "せい") {
                        throw AssertionError("multi_reading[1]: got ${second.term}/${second.reading}")
                    }
                    if (second.articles.first().contentSha256 != EXPECTED_SEI_SHA256) {
                        throw AssertionError("multi_reading[1]: article sha256 mismatch")
                    }
                }
            }
        }
        if (snapshot.tags != expectedTags) {
            throw AssertionError("tags mismatch: ${snapshot.tags} != $expectedTags")
        }
        if (snapshot.resourceSha256 != RESOURCE_SHA256 || snapshot.resourceByteLen != RESOURCE_TEXT.encodeToByteArray().size) {
            throw AssertionError("resource mismatch: sha=${snapshot.resourceSha256} len=${snapshot.resourceByteLen}")
        }
        if (snapshot.termMetaItemCount != 2) {
            throw AssertionError("termMeta item count ${snapshot.termMetaItemCount} != 2")
        }
        if (snapshot.analyzerEnabled) {
            if (snapshot.analyzeTokenCount <= 0) {
                throw AssertionError("expected Sudachi tokens when analyzer is enabled")
            }
        } else {
            if (snapshot.analyzeTokenCount != 0) {
                throw AssertionError("expected 0 tokens without Sudachi, got ${snapshot.analyzeTokenCount}")
            }
        }
        if (snapshot.lookupJapaneseAtTerms.isEmpty() || snapshot.lookupJapaneseAtTerms.first() != "食べる") {
            throw AssertionError("lookupJapaneseAt terms mismatch: ${snapshot.lookupJapaneseAtTerms}")
        }
        val errs = snapshot.typedErrors
        if (errs.staleResolutionCode != "STALE_RESOLUTION" || errs.staleResolutionRequestId != 950uL) {
            throw AssertionError("stale error mismatch: $errs")
        }
        if (errs.cancelledCode != "CANCELLED" || errs.cancelledRequestId != 951uL) {
            throw AssertionError("cancelled error mismatch: $errs")
        }
        if (errs.missingSnapshotCode != "INVALID_ID" || errs.missingSnapshotRequestId != 952uL) {
            throw AssertionError("missing snapshot error mismatch: $errs")
        }
    }

    fun hashGlossaryItems(glossary: List<GlossaryItem>): String {
        val repr = glossary.joinToString("\n") { item ->
            when (item) {
                is GlossaryItem.Text -> "T:${item.text}"
                is GlossaryItem.StructuredContent -> "S:${item.rawJson}"
                is GlossaryItem.Image -> "I:${item.path}:${item.rawJson}"
                is GlossaryItem.FormOf -> "F:${item.term}:${item.rules.joinToString(",")}"
                else -> "U"
            }
        }
        return sha256Hex(repr.encodeToByteArray())
    }

    fun canonicalizeWord(word: WordDetails): CanonicalWord {
        val articles = word.sections.flatMap { sec ->
            sec.articles.map { art ->
                CanonicalArticle(
                    contentSha256 = hashGlossaryItems(art.glossary),
                    tags = art.definitionTags + art.termTags,
                )
            }
        }
        return CanonicalWord(
            term = word.term,
            reading = word.reading,
            matchedSpan = CanonicalSpan(
                word.span.utf8.start,
                word.span.utf8.end,
                word.span.utf16.start,
                word.span.utf16.end,
            ),
            articles = articles,
        )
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
     * Imports the deterministic benchmark dictionary into [storeDir] and runs full reader parity
     * against the pinned Rust reference, including UTF-8/UTF-16 span checks, article content hashes,
     * tags, lazy/eager parity, typed errors, Task 2 cross-session request ID isolation, and Task 3
     * 32x undelivered cancellation + 33rd resolution replay.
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
                            val canonicalTaps = linkedMapOf<String, CanonicalTap>()
                            for ((idx, tap) in taps.withIndex()) {
                                val eager = session.lookupWords(tap.text, tap.positionUtf16.toInt())
                                session.resolve(tap.text, tap.positionUtf16.toInt()).use { handle ->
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
                                    val loaded = handle.loadWords(handle.words)
                                    val loadedDetails = loaded.map { it.details }
                                    if (loadedDetails != eager.words) {
                                        throw AssertionError("${tap.id}: lazy loaded words != eager words")
                                    }
                                    canonicalTaps[tap.id] = CanonicalTap(
                                        id = tap.id,
                                        outcome = eager.decision.outcome,
                                        contextStatus = eager.decision.contextStatus,
                                        limitsReached = eager.decision.limitsReached,
                                        resolvedUtf8 = eager.decision.resolvedPosition.utf8,
                                        resolvedUtf16 = eager.decision.resolvedPosition.utf16,
                                        highlight = eager.decision.highlight?.let { hl ->
                                            CanonicalSpan(hl.utf8.start, hl.utf8.end, hl.utf16.start, hl.utf16.end)
                                        },
                                        words = eager.words.map(::canonicalizeWord),
                                    )
                                }
                            }

                            // Replay Task 2: two sessions on one engine get isolated request IDs.
                            engine.session().use { sibling ->
                                val r1 = session.lookupExact("食べる")
                                val r2 = sibling.lookupExact("食べる")
                                check(r1.requestId != r2.requestId) {
                                    "sibling sessions reused requestId ${r1.requestId}"
                                }
                            }

                            // Replay Task 3: 32 undelivered cancellations + 33rd request succeeds.
                            val firstTap = taps.first()
                            repeat(32) {
                                val gate = CountDownLatch(1)
                                worker.execute { gate.await(10, TimeUnit.SECONDS) }
                                val call = launch(start = CoroutineStart.UNDISPATCHED) {
                                    session.resolve(firstTap.text, firstTap.positionUtf16.toInt()).use {
                                        error("cancelled result delivered")
                                    }
                                }
                                gate.countDown()
                                worker.submit {}.get(10, TimeUnit.SECONDS)
                                call.cancelAndJoin()
                            }
                            session.resolve(firstTap.text, firstTap.positionUtf16.toInt()).use { handle ->
                                check(handle.words.first().term == firstTap.expectedTopTerm)
                            }

                            // Typed error parity (correlated request IDs) via generated FfiSession.
                            val typedErrors = verifyGeneratedTypedErrors(storeDir)

                            val tags = session.tags(snapshotId).tags.map {
                                CanonicalTag(it.name, it.category, it.order, it.notes, it.score)
                            }
                            val resourceBytes = session.loadResource(snapshotId, RESOURCE_PATH).bytes
                                ?: throw AssertionError("missing resource $RESOURCE_PATH")
                            val termMeta = session.termMeta(
                                listOf(
                                    TermKey(term = "食べる", reading = "たべる"),
                                    TermKey(term = "猫", reading = "ねこ"),
                                ),
                            )
                            val analyzed = session.analyzeText(firstTap.text)
                            val jpAt = session.lookupJapaneseAt(
                                text = firstTap.text,
                                position = firstTap.positionUtf16.toInt(),
                                unit = CoordinateUnit.UTF16_CODE_UNITS,
                                options = JapaneseLookupOptions(
                                    ranking = JapaneseRanking.LEXICAL,
                                    transformationRanking = TransformationRanking.PATH_LENGTH,
                                ),
                            )

                            val canonical = CanonicalSnapshot(
                                analyzerEnabled = analyzer != null,
                                taps = canonicalTaps,
                                tags = tags,
                                resourceSha256 = sha256Hex(resourceBytes),
                                resourceByteLen = resourceBytes.size,
                                termMetaItemCount = termMeta.items.size,
                                analyzeTokenCount = analyzed.tokens.size,
                                lookupJapaneseAtTerms = jpAt.hits.map { it.hit.term },
                                typedErrors = typedErrors,
                            )
                            verifyCanonicalSnapshot(canonical)

                            // Also verify public API maps missing snapshot to TachibanaException.
                            try {
                                session.metadata("nonexistent-snapshot")
                                error("expected TachibanaException for missing snapshot")
                            } catch (err: TachibanaException) {
                                check(err.code == ContractErrorCode.INVALID_ID) {
                                    "unexpected error code ${err.code}"
                                }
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

    private fun verifyGeneratedTypedErrors(storeDir: String): CanonicalTypedErrors {
        val ffiEngine = FfiEngine.open(storeDir, HostEngineOptions(frequency = HostFrequency.Off))
        val ffiSession = ffiEngine.session()
        val activeCancel = FfiCancellation()
        val cancelled = FfiCancellation()
        try {
            val tap0 = taps.first()
            val req = ResolveRequest(
                schemaVersion = 2u,
                requestId = 949uL,
                text = tap0.text,
                position = tap0.positionUtf16,
                unit = CoordinateUnit.UTF16_CODE_UNITS,
            )
            val res = ffiSession.resolve(req, activeCancel)
            ffiSession.releaseResolution(res.resolutionId)

            val staleErr = try {
                ffiSession.loadSelected(
                    LoadSelectedRequest(
                        schemaVersion = 2u,
                        requestId = 950uL,
                        resolutionId = res.resolutionId,
                        wordIds = emptyList(),
                    ),
                    activeCancel,
                )
                error("expected StaleResolution")
            } catch (e: FfiException.Host) {
                e
            }

            cancelled.cancel()
            val cancelledErr = try {
                ffiSession.resolve(req.copy(requestId = 951uL), cancelled)
                error("expected Cancelled")
            } catch (e: FfiException.Host) {
                e
            }

            val missingErr = try {
                ffiSession.metadata(MetadataRequest(requestId = 952uL, snapshotId = "nonexistent-snapshot"))
                error("expected missing snapshot error")
            } catch (e: FfiException.Host) {
                e
            }

            return CanonicalTypedErrors(
                staleResolutionCode = staleErr.code.name,
                staleResolutionRequestId = staleErr.requestId,
                cancelledCode = cancelledErr.code.name,
                cancelledRequestId = cancelledErr.requestId,
                missingSnapshotCode = missingErr.code.name,
                missingSnapshotRequestId = missingErr.requestId,
            )
        } finally {
            cancelled.close()
            activeCancel.close()
            ffiSession.close()
            ffiEngine.close()
        }
    }
}
