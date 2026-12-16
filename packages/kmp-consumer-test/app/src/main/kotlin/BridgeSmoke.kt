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

object BridgeSmoke {
    fun run(context: Context) = runBlocking {
        check(TachibanaEngine.contractSchemaVersion == 2u)
        val root = File(context.cacheDir, UUID.randomUUID().toString())
        val dictionary = File(context.filesDir, "system.dic")
        try {
            val snapshot = TachibanaCatalog.open(root.path).use { catalog ->
                val flow: Flow<ImportEvent> = catalog.importBytesFlow(archive())
                flow.toList().filterIsInstance<ImportEvent.Completed>().single().dictionary.snapshotId
            }
            val worker = Executors.newSingleThreadExecutor()
            worker.asCoroutineDispatcher().use { dispatcher ->
                val analyzer = if (dictionary.exists()) TachibanaSudachi.open(dictionary.path) else null
                analyzer.use {
                    TachibanaEngine.open(root.path, sudachi = analyzer, dispatcher = dispatcher).use { engine ->
                        engine.session().use { session ->
                            check(session.hasContextAnalyzer == (analyzer != null))
                            val text = "🍣食べました"
                            if (analyzer != null) check(session.analyzeText(text).tokens.isNotEmpty())
                            repeat(32) {
                                val gate = CountDownLatch(1)
                                worker.execute { gate.await(10, TimeUnit.SECONDS) }
                                val call = launch(start = CoroutineStart.UNDISPATCHED) {
                                    session.resolve(text, 2u).use { error("cancelled result delivered") }
                                }
                                gate.countDown()
                                worker.submit {}.get(10, TimeUnit.SECONDS)
                                call.cancelAndJoin()
                            }
                            val eager = session.lookupWords(text, 2u)
                            session.resolve(text, 2u).use { handle ->
                                check(handle.decision == eager.decision)
                                check(handle.words.first().term == "食べる")
                                val loaded = handle.loadWords(handle.words)
                                check(loaded.words.map { it.details } == eager.words)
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
