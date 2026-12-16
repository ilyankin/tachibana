package io.github.ilyankin.tachibana

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.*
import kotlin.test.*

class CancellationTest {
    @Test
    fun cancellationSignalsBeforeBlockingCallReturns() = runBlocking {
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val signals = AtomicInteger()
        val task = launch(start = CoroutineStart.UNDISPATCHED) {
            runCancellable(Dispatchers.IO, { signals.incrementAndGet() }) {
                entered.countDown()
                check(release.await(10, TimeUnit.SECONDS))
            }
        }
        try {
            assertTrue(entered.await(5, TimeUnit.SECONDS))
            task.cancel()
            task.cancel()
            assertEquals(1, signals.get())
        } finally {
            release.countDown()
            task.join()
        }
    }

    @Test
    fun queuedCancellationSkipsWorkerAndSuccessfulCallDisarmsCallback() = runBlocking {
        var calls = 0
        val dispatcher = kotlinx.coroutines.test.StandardTestDispatcher()
        val queued = launch(start = CoroutineStart.UNDISPATCHED) {
            runCancellable(dispatcher, { calls++ }) { calls++ }
        }
        queued.cancel()
        dispatcher.scheduler.runCurrent()
        queued.join()
        assertEquals(0, calls)
        runCancellable(Dispatchers.IO, { calls++ }) { 42 }
        assertEquals(0, calls)
    }
}
