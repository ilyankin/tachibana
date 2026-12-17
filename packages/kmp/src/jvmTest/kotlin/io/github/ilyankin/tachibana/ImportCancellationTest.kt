package io.github.ilyankin.tachibana

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.*
import uniffi.tachibana.ImportRequest
import kotlin.test.*
import kotlin.time.Duration.Companion.milliseconds

class ImportCancellationTest {
    @Test
    fun failingProgressCallbackCancelsBeforeReplacement() = runBlocking {
        val dir = createTempDirectory("cancel-import")
        try {
            TachibanaCatalog.open(dir).use { catalog ->
                val previous = catalog.importBytes(buildTestYomitanZip("Test", "old"))
                val ready = CompletableDeferred<Unit>()
                val failing = CompletableDeferred<Unit>()
                val release = CountDownLatch(1)
                val failure = IllegalStateException("progress failed")
                supervisorScope {
                    val task = async {
                        catalog.runImport({ ready.await(); failing.complete(Unit); throw failure }, 1.milliseconds) { job ->
                            ready.complete(Unit)
                            check(release.await(5, TimeUnit.SECONDS))
                            catalog.ffi.importBytes(
                                buildTestYomitanZip("Test", "new"),
                                ImportRequest(replace = previous.dictionaryId),
                                job,
                            )
                        }
                    }
                    failing.await()
                    release.countDown()
                    assertEquals(failure.message, assertFailsWith<IllegalStateException> { task.await() }.message)
                }
                assertEquals("old", catalog.list().single().revision)
            }
        } finally {
            deleteDirectoryRecursively(dir)
        }
    }
}
