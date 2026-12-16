package io.github.ilyankin.bench

import io.github.ilyankin.tachibana.benchmark.ParityTest
import io.github.ilyankin.tachibana.benchmark.PayloadCases
import java.io.File
import java.nio.file.Files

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
    PayloadCases.verifyAll(JnaPayloadTransport)

    val tempDir = Files.createTempDirectory("tachibana-verify-jna-").toFile()
    try {
        ParityTest.verifyReader(
            storeDir = tempDir.path,
            sudachiPath = sudachi,
            tamperSpan = tamperSpan,
        )
    } finally {
        tempDir.deleteRecursively()
    }

    if (payloadOutput != null) {
        val report = PayloadCases.measureAll(JnaPayloadTransport)
        val outFile = File(payloadOutput)
        outFile.parentFile?.mkdirs()
        outFile.writeText(report.toJson())
        println("wrote $payloadOutput")
    }
    println("jvm-jna VERIFY OK (analyzer=${sudachi ?: "off"})")
}
