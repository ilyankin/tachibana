package io.github.ilyankin.tachibana.benchmark

/**
 * Transport-agnostic synthetic payload verification and cost separation cases (Task 7.2).
 *
 * Varies one payload dimension at a time across scalar, input-only checksum, output-only prebuilt,
 * round-trip echo, and handle lifecycle calls. Results are consumed in timed loops while full hash
 * verification runs outside measurement windows. Any timing derived by subtraction is explicitly
 * labelled as an estimate.
 */
data class PayloadRecord(
    val id: ULong,
    val score: Int,
    val term: String,
    val reading: String,
    val tags: List<String>,
)

data class UnsupportedTypeReport(
    val typeName: String,
    val reason: String,
)

interface PayloadTransport {
    val name: String
    fun unsupportedTypes(): List<UnsupportedTypeReport> = emptyList()
    fun noop()
    fun addI64(a: Long, b: Long): Long
    fun echoString(input: String): String
    fun checksumString(input: String): ULong
    fun prebuiltString(codePoints: UInt): String
    fun echoBytes(input: ByteArray): ByteArray
    fun checksumBytes(input: ByteArray): ULong
    fun prebuiltBytes(len: UInt): ByteArray
    fun echoRecords(records: List<PayloadRecord>): List<PayloadRecord>
    fun checksumRecords(records: List<PayloadRecord>): ULong
    fun prebuiltRecords(count: UInt): List<PayloadRecord>
    fun createReadAndReleaseHandle(seed: ULong): ULong
    fun liveHandleCount(): ULong
}

data class PayloadMetric(
    val name: String,
    val samples: Int,
    val minNs: Long,
    val p50Ns: Long,
    val p95Ns: Long,
    val p99Ns: Long,
    val maxNs: Long,
    val meanNs: Double,
    val allocatedBytesPerOp: Long?,
    val sink: Long,
)

data class SubtractionEstimate(
    val name: String,
    val kind: String = "estimate_from_subtraction",
    val formula: String,
    val estimatedP50Ns: Long,
)

data class PayloadReport(
    val transport: String,
    val unsupportedTypes: List<UnsupportedTypeReport>,
    val metrics: List<PayloadMetric>,
    val estimates: List<SubtractionEstimate>,
) {
    fun toJson(): String = buildString {
        append("{\n")
        append("  \"transport\": \"${escapeJson(transport)}\",\n")
        append("  \"unsupported_types\": [")
        append(
            unsupportedTypes.joinToString(", ") {
                "{\"type\":\"${escapeJson(it.typeName)}\",\"reason\":\"${escapeJson(it.reason)}\"}"
            },
        )
        append("],\n")
        append("  \"metrics\": {\n")
        metrics.forEachIndexed { idx, m ->
            val allocStr = m.allocatedBytesPerOp?.toString() ?: "null"
            append(
                "    \"${escapeJson(m.name)}\": {" +
                    "\"samples\":${m.samples}," +
                    "\"min_ns\":${m.minNs}," +
                    "\"p50_ns\":${m.p50Ns}," +
                    "\"p95_ns\":${m.p95Ns}," +
                    "\"p99_ns\":${m.p99Ns}," +
                    "\"max_ns\":${m.maxNs}," +
                    "\"mean_ns\":${"%.3f".format(java.util.Locale.US, m.meanNs)}," +
                    "\"allocated_bytes_per_op\":$allocStr}",
            )
            if (idx + 1 < metrics.size) append(',')
            append('\n')
        }
        append("  },\n")
        append("  \"estimates\": [\n")
        estimates.forEachIndexed { idx, e ->
            append(
                "    {\"name\":\"${escapeJson(e.name)}\"," +
                    "\"kind\":\"${e.kind}\"," +
                    "\"formula\":\"${escapeJson(e.formula)}\"," +
                    "\"estimated_p50_ns\":${e.estimatedP50Ns}}",
            )
            if (idx + 1 < estimates.size) append(',')
            append('\n')
        }
        append("  ]\n")
        append("}\n")
    }

    private fun escapeJson(s: String): String =
        s.replace("\\", "\\\\").replace("\"", "\\\"").replace("\n", "\\n")
}

object PayloadCases {
    const val ADD_A = 41_234_567_890_123L
    const val ADD_B = -987_654_321_098L
    const val ADD_EXPECTED = 40_246_913_569_025L
    const val HANDLE_SEED = 123_456_789uL

    val STRING_CODE_POINTS = listOf(16, 256, 4096)
    val BYTE_LENGTHS = listOf(1024, 65_536, 1_048_576)
    val RECORD_COUNTS = listOf(1, 1000, 10_000)

    fun buildRecords(count: Int): List<PayloadRecord> = List(count) { idx ->
        PayloadRecord(
            id = idx.toULong(),
            score = (idx % 1000) - 500,
            term = "食べる$idx",
            reading = "たべる$idx",
            tags = listOf("v1", "ichidan"),
        )
    }

    private fun fnv1aStep(startHash: ULong, bytes: ByteArray): ULong {
        var hash = startHash
        for (b in bytes) {
            hash = hash xor (b.toUByte().toULong())
            hash *= 0x00000100000001b3uL
        }
        return hash
    }

    private fun le64(v: ULong): ByteArray = ByteArray(8) { i -> ((v shr (i * 8)) and 0xffuL).toByte() }
    private fun le32(v: Int): ByteArray = ByteArray(4) { i -> ((v ushr (i * 8)) and 0xff).toByte() }

    fun expectedRecordsChecksum(records: List<PayloadRecord>): ULong {
        var hash = 0xcbf29ce484222325uL
        for (rec in records) {
            hash = fnv1aStep(hash, le64(rec.id))
            hash = fnv1aStep(hash, le32(rec.score))
            hash = fnv1aStep(hash, rec.term.encodeToByteArray())
            hash = fnv1aStep(hash, rec.reading.encodeToByteArray())
            for (tag in rec.tags) {
                hash = fnv1aStep(hash, tag.encodeToByteArray())
            }
        }
        return hash
    }

    /** Rejects any invalid output before speed measurement begins. */
    fun verifyAll(transport: PayloadTransport) {
        transport.noop()
        val sum = transport.addI64(ADD_A, ADD_B)
        if (sum != ADD_EXPECTED) {
            throw AssertionError("${transport.name}: addI64($ADD_A, $ADD_B) = $sum, expected $ADD_EXPECTED")
        }

        for (cp in STRING_CODE_POINTS) {
            val expected = ParityTest.buildString(cp)
            val expectedHash = ParityTest.fnv1a64(expected.encodeToByteArray())
            val echoed = transport.echoString(expected)
            if (echoed != expected) {
                throw AssertionError("${transport.name}: echoString($cp) content mismatch")
            }
            val inHash = transport.checksumString(expected)
            if (inHash != expectedHash) {
                throw AssertionError("${transport.name}: checksumString($cp) = $inHash, expected $expectedHash")
            }
            val prebuilt = transport.prebuiltString(cp.toUInt())
            if (prebuilt != expected) {
                throw AssertionError("${transport.name}: prebuiltString($cp) content mismatch")
            }
        }

        for (len in BYTE_LENGTHS) {
            val expected = ParityTest.buildBytes(len)
            val expectedHash = ParityTest.fnv1a64(expected)
            val echoed = transport.echoBytes(expected)
            if (!echoed.contentEquals(expected)) {
                throw AssertionError("${transport.name}: echoBytes($len) content mismatch")
            }
            val inHash = transport.checksumBytes(expected)
            if (inHash != expectedHash) {
                throw AssertionError("${transport.name}: checksumBytes($len) = $inHash, expected $expectedHash")
            }
            val prebuilt = transport.prebuiltBytes(len.toUInt())
            if (!prebuilt.contentEquals(expected)) {
                throw AssertionError("${transport.name}: prebuiltBytes($len) content mismatch")
            }
        }

        for (count in RECORD_COUNTS) {
            val expected = buildRecords(count)
            val expectedHash = expectedRecordsChecksum(expected)
            val echoed = transport.echoRecords(expected)
            if (echoed != expected) {
                throw AssertionError("${transport.name}: echoRecords($count) mismatch (size=${echoed.size})")
            }
            val inHash = transport.checksumRecords(expected)
            if (inHash != expectedHash) {
                throw AssertionError("${transport.name}: checksumRecords($count) = $inHash, expected $expectedHash")
            }
            val prebuilt = transport.prebuiltRecords(count.toUInt())
            if (prebuilt != expected) {
                throw AssertionError("${transport.name}: prebuiltRecords($count) mismatch (size=${prebuilt.size})")
            }
        }

        val liveBefore = transport.liveHandleCount()
        val handleVal = transport.createReadAndReleaseHandle(HANDLE_SEED)
        if (handleVal != HANDLE_SEED) {
            throw AssertionError("${transport.name}: handle value $handleVal != $HANDLE_SEED")
        }
        val liveAfter = transport.liveHandleCount()
        if (liveAfter != liveBefore) {
            throw AssertionError("${transport.name}: handle leaked (before=$liveBefore, after=$liveAfter)")
        }
    }

    /** Measures payload cases after verifying parity; allocations are measured in a separate pass. */
    fun measureAll(
        transport: PayloadTransport,
        warmup: Int = 50,
        iterations: Int = 200,
    ): PayloadReport {
        verifyAll(transport)
        val metrics = mutableListOf<PayloadMetric>()
        val byName = mutableMapOf<String, PayloadMetric>()

        fun record(name: String, w: Int = warmup, iters: Int = iterations, op: () -> Long) {
            for (i in 0 until w) op()
            val samples = LongArray(iters)
            var sink = 0L
            for (i in 0 until iters) {
                val t0 = System.nanoTime()
                sink += op()
                samples[i] = System.nanoTime() - t0
            }
            // Measure allocations separately to avoid perturbing timing samples.
            val allocBytes = measureAllocBytesPerOp(iters.coerceAtMost(50), op)
            samples.sort()
            val mean = samples.sum().toDouble() / samples.size
            val m = PayloadMetric(
                name = name,
                samples = samples.size,
                minNs = samples.first(),
                p50Ns = samples[(samples.size - 1) * 50 / 100],
                p95Ns = samples[(samples.size - 1) * 95 / 100],
                p99Ns = samples[(samples.size - 1) * 99 / 100],
                maxNs = samples.last(),
                meanNs = mean,
                allocatedBytesPerOp = allocBytes,
                sink = sink,
            )
            metrics.add(m)
            byName[name] = m
        }

        record("noop") {
            transport.noop()
            1L
        }
        record("add_i64") { transport.addI64(ADD_A, ADD_B) }

        for (cp in STRING_CODE_POINTS) {
            val s = ParityTest.buildString(cp)
            val uCp = cp.toUInt()
            record("checksum_string_$cp") { transport.checksumString(s).toLong() }
            record("prebuilt_string_$cp") { transport.prebuiltString(uCp).length.toLong() }
            record("echo_string_$cp") { transport.echoString(s).length.toLong() }
        }

        for (len in BYTE_LENGTHS) {
            val b = ParityTest.buildBytes(len)
            val uLen = len.toUInt()
            val iters = if (len >= 1_048_576) iterations.coerceAtMost(50) else iterations
            val w = if (len >= 1_048_576) warmup.coerceAtMost(10) else warmup
            record("checksum_bytes_$len", w, iters) { transport.checksumBytes(b).toLong() }
            record("prebuilt_bytes_$len", w, iters) { transport.prebuiltBytes(uLen).size.toLong() }
            record("echo_bytes_$len", w, iters) { transport.echoBytes(b).size.toLong() }
        }

        for (count in RECORD_COUNTS) {
            val recs = buildRecords(count)
            val uCount = count.toUInt()
            val iters = if (count >= 10_000) iterations.coerceAtMost(30) else iterations
            val w = if (count >= 10_000) warmup.coerceAtMost(5) else warmup
            record("checksum_records_$count", w, iters) { transport.checksumRecords(recs).toLong() }
            record("prebuilt_records_$count", w, iters) { transport.prebuiltRecords(uCount).size.toLong() }
            record("echo_records_$count", w, iters) { transport.echoRecords(recs).size.toLong() }
        }

        record("handle_lifecycle") { transport.createReadAndReleaseHandle(HANDLE_SEED).toLong() }

        val estimates = mutableListOf<SubtractionEstimate>()
        for (cp in STRING_CODE_POINTS) {
            val echo = byName["echo_string_$cp"] ?: continue
            val inOnly = byName["checksum_string_$cp"] ?: continue
            val outOnly = byName["prebuilt_string_$cp"] ?: continue
            estimates.add(
                SubtractionEstimate(
                    name = "est_output_string_$cp",
                    formula = "echo_string_$cp - checksum_string_$cp",
                    estimatedP50Ns = echo.p50Ns - inOnly.p50Ns,
                ),
            )
            estimates.add(
                SubtractionEstimate(
                    name = "est_input_string_$cp",
                    formula = "echo_string_$cp - prebuilt_string_$cp",
                    estimatedP50Ns = echo.p50Ns - outOnly.p50Ns,
                ),
            )
        }
        for (count in RECORD_COUNTS) {
            val echo = byName["echo_records_$count"] ?: continue
            val inOnly = byName["checksum_records_$count"] ?: continue
            val outOnly = byName["prebuilt_records_$count"] ?: continue
            estimates.add(
                SubtractionEstimate(
                    name = "est_output_records_$count",
                    formula = "echo_records_$count - checksum_records_$count",
                    estimatedP50Ns = echo.p50Ns - inOnly.p50Ns,
                ),
            )
            estimates.add(
                SubtractionEstimate(
                    name = "est_input_records_$count",
                    formula = "echo_records_$count - prebuilt_records_$count",
                    estimatedP50Ns = echo.p50Ns - outOnly.p50Ns,
                ),
            )
        }

        return PayloadReport(
            transport = transport.name,
            unsupportedTypes = transport.unsupportedTypes(),
            metrics = metrics,
            estimates = estimates,
        )
    }

    /**
     * Uses com.sun.management.ThreadMXBean reflectively on desktop JVM so this file stays portable
     * across both Android and desktop JVM without extra dependencies.
     */
    private fun measureAllocBytesPerOp(iterations: Int, op: () -> Long): Long? {
        return try {
            val factory = Class.forName("java.lang.management.ManagementFactory")
            val bean = factory.getMethod("getThreadMXBean").invoke(null)
            val sunIface = Class.forName("com.sun.management.ThreadMXBean")
            if (!sunIface.isInstance(bean)) return null
            val supported = sunIface.getMethod("isThreadAllocatedMemorySupported").invoke(bean) as Boolean
            if (!supported) return null
            val method = sunIface.getMethod("getCurrentThreadAllocatedBytes")
            val before = method.invoke(bean) as Long
            var sink = 0L
            for (i in 0 until iterations) sink += op()
            val after = method.invoke(bean) as Long
            if (sink == Long.MIN_VALUE) return null
            ((after - before).coerceAtLeast(0L)) / iterations.coerceAtLeast(1)
        } catch (_: Throwable) {
            null
        }
    }
}
