package io.github.ilyankin.tachibana

import kotlin.concurrent.atomics.AtomicBoolean
import kotlin.concurrent.atomics.ExperimentalAtomicApi
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext

/** Signal the blocking call from the cancelling thread. Keep its token alive until both sides return. */
@OptIn(ExperimentalAtomicApi::class)
internal suspend fun <T> runCancellable(
    dispatcher: CoroutineDispatcher,
    onCancel: () -> Unit,
    block: () -> T,
): T = withContext(dispatcher) {
    val armed = AtomicBoolean(true)
    val signalled = CompletableDeferred<Unit>()
    try {
        suspendCancellableCoroutine { continuation ->
            continuation.invokeOnCancellation {
                if (armed.exchange(false)) {
                    try {
                        onCancel()
                    } finally {
                        signalled.complete(Unit)
                    }
                }
            }
            if (continuation.isActive) {
                continuation.resumeWith(runCatching { mapFfiErrors(block) })
            }
        }
    } finally {
        if (!armed.exchange(false)) withContext(NonCancellable) { signalled.await() }
    }
}

/**
 * Ownership passes to the caller only after the dispatch back succeeds. A cancellation handler on
 * the worker continuation alone would miss cancellation during the return from withContext.
 */
internal suspend fun <T : AutoCloseable> acquireNative(
    dispatcher: CoroutineDispatcher,
    onCancel: () -> Unit = {},
    acquire: () -> T,
): T {
    var pending: T? = null
    try {
        return runCancellable(dispatcher, onCancel) {
            acquire().also { pending = it }
        }
    } catch (failure: Throwable) {
        try {
            pending?.close()
        } catch (cleanup: Throwable) {
            failure.addSuppressed(cleanup)
        }
        throw failure
    }
}
