package io.github.ilyankin.bench

import java.io.File
import java.nio.file.Files
import uniffi.ffi_bench_fixture.BenchHandle
import uniffi.ffi_bench_fixture.BenchRecord
import uniffi.ffi_bench_fixture.FfiBenchFixture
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
import uniffi.tachibana_ffi.FfiSudachi
import uniffi.tachibana_ffi.TachibanaFfi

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
    return FfmFixtureData.sha256Hex(repr.encodeToByteArray())
}

private fun verifySyntheticFfm() {
    FfiBenchFixture.noop()
    check(FfiBenchFixture.addI64(FfmFixtureData.ADD_A, FfmFixtureData.ADD_B) == FfmFixtureData.ADD_EXPECTED)
    for (cp in listOf(16, 256, 4096)) {
        val expected = FfmFixtureData.buildString(cp)
        val expectedHash = FfmFixtureData.fnv1a64(expected.encodeToByteArray())
        check(FfiBenchFixture.echoString(expected) == expected) { "echoString($cp) mismatch" }
        check(FfiBenchFixture.checksumString(expected) == expectedHash) { "checksumString($cp) mismatch" }
        check(FfiBenchFixture.prebuiltString(cp) == expected) { "prebuiltString($cp) mismatch" }
    }
    for (len in listOf(1024, 65_536, 1_048_576)) {
        val expected = FfmFixtureData.buildBytes(len)
        val expectedHash = FfmFixtureData.fnv1a64(expected)
        check(FfiBenchFixture.echoBytes(expected).contentEquals(expected)) { "echoBytes($len) mismatch" }
        check(FfiBenchFixture.checksumBytes(expected) == expectedHash) { "checksumBytes($len) mismatch" }
        check(FfiBenchFixture.prebuiltBytes(len).contentEquals(expected)) { "prebuiltBytes($len) mismatch" }
    }
    for (count in listOf(1, 1000, 10_000)) {
        val expected = FfmFixtureData.buildRecords(count)
        check(FfiBenchFixture.echoRecords(expected) == expected) { "echoRecords($count) mismatch" }
        check(FfiBenchFixture.prebuiltRecords(count) == expected) { "prebuiltRecords($count) mismatch" }
        check(FfiBenchFixture.checksumRecords(expected) == FfiBenchFixture.checksumRecords(FfiBenchFixture.prebuiltRecords(count)))
    }
    val before = FfiBenchFixture.liveHandleCount()
    val v = BenchHandle(FfmFixtureData.HANDLE_SEED).use { it.value() }
    check(v == FfmFixtureData.HANDLE_SEED && FfiBenchFixture.liveHandleCount() == before) {
        "BenchHandle lifecycle/leak check failed"
    }
}

private fun verifyReaderFfm(sudachiPath: String?, tamperSpan: Boolean) {
    check(TachibanaFfi.contractSchemaVersion() == 2) { "unexpected contractSchemaVersion" }
    val storeDir = Files.createTempDirectory("tachibana-verify-ffm-").toFile()
    try {
        val snapshotId = FfiCatalog.open(storeDir.path).use { catalog ->
            FfiImportJob().use { job ->
                catalog.importBytes(FfmFixtureData.buildBenchmarkZip(), ImportRequest(null), job).snapshotId()
            }
        }
        val sudachi = sudachiPath?.let { FfiSudachi.open(it) }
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
                    check(dec.outcome() == tap.expOutcome) { "${tap.id}: outcome ${dec.outcome()} != ${tap.expOutcome}" }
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

            // 33rd resolution test + StaleResolution / Cancelled / InvalidId typed errors.
            val req0 = ResolveRequest(2, 900L, "🍣食べました", 2, CoordinateUnit.UTF16_CODE_UNITS, null, null, emptyList())
            var lastId = session.resolve(req0, cancel).resolutionId()
            session.releaseResolution(lastId)
            repeat(32) { seq ->
                val r = session.resolve(
                    ResolveRequest(2, 901L + seq, "🍣食べました", 2, CoordinateUnit.UTF16_CODE_UNITS, null, null, emptyList()),
                    cancel,
                )
                lastId = r.resolutionId()
                session.releaseResolution(lastId)
            }

            try {
                session.loadSelected(LoadSelectedRequest(2, 950L, lastId, emptyList()), cancel)
                error("expected StaleResolution")
            } catch (e: FfiException.Host) {
                check(e.code() == ContractErrorCode.STALE_RESOLUTION && e.requestId() == 950L) { "stale err mismatch: $e" }
            }

            FfiCancellation().use { c ->
                c.cancel()
                try {
                    session.resolve(ResolveRequest(2, 951L, "🍣食べました", 2, CoordinateUnit.UTF16_CODE_UNITS, null, null, emptyList()), c)
                    error("expected Cancelled")
                } catch (e: FfiException.Host) {
                    check(e.code() == ContractErrorCode.CANCELLED && e.requestId() == 951L) { "cancelled err mismatch: $e" }
                }
            }

            try {
                session.metadata(MetadataRequest(952L, "nonexistent-snapshot"))
                error("expected InvalidId")
            } catch (e: FfiException.Host) {
                check(e.code() == ContractErrorCode.INVALID_ID && e.requestId() == 952L) { "missing err mismatch: $e" }
            }

            // Tags, resource SHA-256, termMeta, analyzeText, lookupJapaneseAt.
            val tags = session.tags(TagsRequest(499L, snapshotId)).tags()
            check(tags.size == 2 && tags[0].name() == "v1" && tags[1].name() == "n")
            val resBytes = session.loadResource(ResourceRequest(500L, snapshotId, FfmFixtureData.RESOURCE_PATH)).bytes()
                ?: error("missing resource")
            check(FfmFixtureData.sha256Hex(resBytes) == FfmFixtureData.RESOURCE_SHA256)
            val tm = session.termMeta(TermMetaRequest(501L, listOf(TermKey("食べる", "たべる"), TermKey("猫", "ねこ"))))
            check(tm.items().size == 2)
            val an = session.analyzeText(AnalyzeTextRequest(502L, "🍣食べました"))
            if (sudachi != null) check(an.tokens().isNotEmpty()) else check(an.tokens().isEmpty())
            val jp = session.lookupJapaneseAt(
                JapaneseLookupAtRequest(503L, "🍣食べました", 2, CoordinateUnit.UTF16_CODE_UNITS, FfmFixtureData.defaultJapaneseLookupOptions()),
            )
            check(jp.hits().isNotEmpty() && jp.hits().first().hit().term() == "食べる")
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

fun main(args: Array<String>) {
    var tamperSpan = false
    var payloadOutput: String? = null
    var i = 0
    while (i < args.size) {
        when (args[i]) {
            "--verify" -> Unit
            "--tamper-span" -> tamperSpan = true
            "--payload-output" -> {
                i += 1
                payloadOutput = args[i]
            }
            else -> error("Unknown arg: ${args[i]}")
        }
        i += 1
    }
    val sudachi = System.getProperty("tachibana.bench.sudachi")?.takeIf { it.isNotBlank() }
    verifySyntheticFfm()
    verifyReaderFfm(sudachi, tamperSpan)
    if (payloadOutput != null) {
        val outFile = File(payloadOutput)
        outFile.parentFile?.mkdirs()
        outFile.writeText("""{"transport":"jvm-ffm","note":"Use JMH JSON output for timed metrics; synthetic parity verified."}""" + "\n")
    }
    println("jvm-ffm VERIFY OK (analyzer=${sudachi ?: "off"})")
}
