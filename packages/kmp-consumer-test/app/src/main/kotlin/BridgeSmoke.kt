package io.github.ilyankin.consumer

import android.content.Context
import io.github.ilyankin.tachibana.*
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.flow.first
import kotlin.time.Duration.Companion.milliseconds

object BridgeSmoke {
    fun run(context: Context) = runBlocking {
        check(TachibanaEngine.contractSchemaVersion == 2u)
        val root = File(context.cacheDir, UUID.randomUUID().toString())
        val dictionary = File(context.filesDir, "system.dic")
        try {
            val snapshot = Tachibana.open(root.path).use { client ->
                check(client.lookupWords("猫", 0).words.isEmpty())
                val flow: Flow<ImportEvent> = client.dictionaries.importBytesFlow(
                    archive(), progressInterval = 100.milliseconds,
                )
                val installed = flow.toList().filterIsInstance<ImportEvent.Completed>().single().dictionary
                check(client.dictionaries.observe().first().single().snapshotId == installed.snapshotId)
                check(client.lookupWords("🍣食べました", 2).words.first().term == "食べる")
                installed.snapshotId
            }
            val worker = Executors.newSingleThreadExecutor()
            worker.asCoroutineDispatcher().use { dispatcher ->
                val analyzer = if (dictionary.exists()) TachibanaSudachi.open(dictionary.path) else null
                analyzer.use {
                    val config = TachibanaOptions(sudachi = analyzer, dispatcher = dispatcher)
                    Tachibana.open(root.path, config).use { client ->
                        client.withReader { session ->
                            check(session.hasContextAnalyzer == (analyzer != null))
                            val text = "🍣食べました"
                            if (analyzer != null) check(session.analyzeText(text).tokens.isNotEmpty())
                            repeat(32) {
                                val gate = CountDownLatch(1)
                                worker.execute { gate.await(10, TimeUnit.SECONDS) }
                                val call = launch(start = CoroutineStart.UNDISPATCHED) {
                                    session.withResolution(text, 2) { error("cancelled result delivered") }
                                }
                                gate.countDown()
                                worker.submit {}.get(10, TimeUnit.SECONDS)
                                call.cancelAndJoin()
                            }
                            val position = text.indexOf('食')
                            val options = ResolveOptions(maxWords = 1)
                            val eager = session.lookupWords(text, position, options)
                            session.withResolution(text, position, options) { handle ->
                                check(handle.decision == eager.decision)
                                check(handle.words.first().term == "食べる")
                                check(handle.loadFirst() == eager.words.single())
                                val loaded = handle.loadAll()
                                check(loaded.map { it.details } == eager.words)
                            }
                            check(session.loadResource(snapshot, "styles.css").bytes?.decodeToString() == "body{}")
                        }
                    }
                }
            }
        } finally {
            root.deleteRecursively()
        }
    }

    private fun archive(): ByteArray {
        val bytes = ByteArrayOutputStream()
        ZipOutputStream(bytes).use { zip ->
            fun file(name: String, content: String) {
                zip.putNextEntry(ZipEntry(name))
                zip.write(content.encodeToByteArray())
                zip.closeEntry()
            }
            file("index.json", """{"title":"Smoke","format":3,"revision":"1"}""")
            file("term_bank_1.json", """[["食べる","たべる","v1","v1",10,["eat"],1,""]]""")
            file("styles.css", "body{}")
        }
        return bytes.toByteArray()
    }
}
