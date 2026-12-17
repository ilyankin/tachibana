package io.github.ilyankin.tachibana

import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlin.coroutines.CoroutineContext
import kotlin.test.*
import kotlinx.coroutines.*
import uniffi.tachibana.ImportPhase

class ManagedConcurrencyTest {
    @Test
    fun thousandLookupsReuseOneSessionWithoutExtraDispatch() = runBlocking {
        val calls = AtomicInteger()
        val dispatcher = object : CoroutineDispatcher() {
            override fun dispatch(context: CoroutineContext, block: Runnable) {
                calls.incrementAndGet()
                Dispatchers.IO.dispatch(context, block)
            }
        }
        inStore { dir ->
            Tachibana.open(dir, TachibanaOptions(dispatcher = dispatcher)).use { client ->
                client.dictionaries.importBytes(buildTestYomitanZip())
                val before = calls.get()
                repeat(1_000) {
                    assertEquals("猫", client.lookupWords("猫", 0).words.single().term)
                }
                // One session acquisition, then one dispatch per lookup.
                assertEquals(1_001, calls.get() - before)
            }
        }
    }

    @Test
    fun cancelledSessionDeliveryAllowsRetry() = runBlocking {
        inStore { dir ->
            val worker = Executors.newSingleThreadExecutor()
            worker.asCoroutineDispatcher().use { dispatcher ->
                Tachibana.open(dir, TachibanaOptions(dispatcher = dispatcher)).use { client ->
                    val gate = CountDownLatch(1)
                    worker.execute { gate.await(5, TimeUnit.SECONDS) }
                    val first = launch(start = CoroutineStart.UNDISPATCHED) {
                        client.withReader { fail("cancelled reader delivered") }
                    }
                    gate.countDown()
                    worker.submit {}.get(5, TimeUnit.SECONDS)
                    first.cancelAndJoin()
                    assertTrue(client.lookupWords("猫", 0).words.isEmpty())
                }
            }
        }
    }

    @Test
    fun cancellationAfterCommitRefreshesReader() = runBlocking {
        inStore { dir ->
            Tachibana.open(dir).use { client ->
                assertTrue(client.lookupWords("猫", 0).words.isEmpty())
                val task = launch {
                    val owner = currentCoroutineContext().job
                    client.dictionaries.importBytes(buildTestYomitanZip(), onProgress = {
                        if (it.phase == ImportPhase.DONE) owner.cancel(CancellationException("after commit"))
                    })
                }
                task.join()
                assertTrue(task.isCancelled)
                assertEquals("猫", client.lookupWords("猫", 0).words.single().term)
            }
        }
    }

    @Test
    fun readsRaceRepeatedImportsAndFailedReplacement() = runBlocking {
        withTimeout(30_000) {
            inStore { dir ->
                Tachibana.open(dir).use { client ->
                    val dictionaries = client.dictionaries
                    val id = dictionaries.importBytes(buildTestYomitanZip()).dictionaryId
                    val start = CompletableDeferred<Unit>()
                    val workers = List(4) {
                        async(Dispatchers.Default) {
                            start.await()
                            repeat(100) {
                                assertEquals("猫", client.lookupWords("猫", 0).words.single().term)
                            }
                        }
                    }
                    start.complete(Unit)
                    repeat(5) { index ->
                        val next = dictionaries.importBytes(buildTestYomitanZip(revision = "v$index"), id)
                        client.withReader { assertEquals(next.snapshotId, it.dictionaries.single().snapshotId) }
                    }
                    workers.awaitAll()
                    assertFailsWith<TachibanaException> { dictionaries.importBytes(byteArrayOf(0), id) }
                    client.withReader { assertEquals("v4", it.dictionaries.single().revision) }
                    assertEquals("猫", client.lookupWords("猫", 0).words.single().term)
                }
            }
        }
    }

    @Test
    fun concurrentReadersFinishDuringReplacementDeletionAndShutdown() = runBlocking {
        withTimeout(20_000) {
            inStore { dir ->
                Tachibana.open(dir).use { client ->
                    val old = client.dictionaries.importBytes(buildTestYomitanZip())
                    val resume = CompletableDeferred<Unit>()
                    val ready = List(8) { CompletableDeferred<Unit>() }
                    val reads = ready.map { signal ->
                        async(Dispatchers.Default) {
                            client.withResolution("猫", 0) {
                                signal.complete(Unit)
                                resume.await()
                                it.loadFirst()?.term
                            }
                        }
                    }
                    ready.awaitAll()
                    val updated = client.dictionaries.importBytes(buildTestYomitanZip(revision = "2"), old.dictionaryId)
                    assertNotEquals(old.snapshotId, updated.snapshotId)
                    client.withReader { assertEquals(updated.snapshotId, it.dictionaries.single().snapshotId) }
                    client.dictionaries.delete(old.dictionaryId)
                    assertTrue(client.lookupWords("猫", 0).words.isEmpty())
                    client.close()
                    resume.complete(Unit)
                    assertEquals(List(8) { "猫" }, reads.awaitAll())
                }
            }
        }
    }
}
