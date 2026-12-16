package io.github.ilyankin.tachibana

import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.*
import kotlin.test.*

class ResolutionDeliveryTest {
    @Test
    fun onlyUndeliveredResourcesAreClosedByTheBridge() = runBlocking {
        val worker = Executors.newSingleThreadExecutor()
        worker.asCoroutineDispatcher().use { dispatcher ->
            var closed = 0
            val gate = CountDownLatch(1)
            worker.execute { gate.await(5, TimeUnit.SECONDS) }
            val task = launch(start = CoroutineStart.UNDISPATCHED) {
                acquireNative(dispatcher) { AutoCloseable { closed++ } }
            }
            gate.countDown()
            worker.submit {}.get(5, TimeUnit.SECONDS)
            task.cancelAndJoin()
            assertEquals(1, closed)
            acquireNative(dispatcher) { AutoCloseable { closed++ } }.use { assertEquals(1, closed) }
            assertEquals(2, closed)
        }
    }

    @Test
    fun cancellationAfterPublicationReturnsEverySlot() = runBlocking {
        val dir = createTempDirectory("delivery")
        try {
            TachibanaCatalog.open(dir).use { it.importBytes(buildTestYomitanZip("Delivery", "1")) }
            val worker = Executors.newSingleThreadExecutor()
            worker.asCoroutineDispatcher().use { dispatcher ->
                TachibanaEngine.open(dir, dispatcher = dispatcher).use { engine ->
                    engine.session().use { session ->
                        repeat(32) {
                            val gate = CountDownLatch(1)
                            worker.execute { gate.await(5, TimeUnit.SECONDS) }
                            val task = launch(start = CoroutineStart.UNDISPATCHED) {
                                session.resolve("食べました", 0u).use { fail("caller should be cancelled") }
                            }
                            gate.countDown()
                            worker.submit {}.get(5, TimeUnit.SECONDS)
                            task.cancelAndJoin()
                        }
                        session.resolve("食べました", 0u).use { handle ->
                            assertEquals("食べる", handle.words.first().term)
                            handle.close()
                        }
                        session.resolve("🛸", 0u).use { assertTrue(it.words.isEmpty()) }
                        session.close()
                        // Capabilities belong to the pinned snapshot and need no live native call.
                        assertFalse(session.hasContextAnalyzer)
                        assertFalse(session.hasFrequencyDictionary)
                        assertEquals(1, session.dictionaries.size)
                    }
                }
            }
        } finally {
            deleteDirectoryRecursively(dir)
        }
    }
}
