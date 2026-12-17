package io.github.ilyankin.tachibana

import kotlin.concurrent.atomics.AtomicLong
import kotlin.concurrent.atomics.ExperimentalAtomicApi
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.withContext
import uniffi.tachibana.HostEngineOptions
import uniffi.tachibana.HostFrequency
import uniffi.tachibana_ffi.FfiEngine
import uniffi.tachibana_ffi.contractSchemaVersion

/**
 * Opened dictionary installation handle. Create one or more [TachibanaSession] instances to perform
 * lookups over pinned snapshots.
 */
@OptIn(ExperimentalAtomicApi::class)
public class TachibanaEngine internal constructor(
    internal val ffi: FfiEngine,
    private val dispatcher: CoroutineDispatcher,
) : AutoCloseable {

    // Legacy calls share one Rust cancellation registry across every session of this engine.
    private val nextRequestId = AtomicLong(1L)

    /** Opens a thread-safe lookup session pinned to the currently active snapshots. */
    public suspend fun session(): TachibanaSession = acquireNative(dispatcher) {
        val native = ffi.session()
        try {
            TachibanaSession(native, nextRequestId, dispatcher)
        } catch (failure: Throwable) {
            native.close()
            throw failure
        }
    }

    /** Pins a session for [block] and closes it on return, failure or cancellation. */
    public suspend fun <T> withSession(block: suspend (TachibanaSession) -> T): T =
        session().use { block(it) }

    /** Verifies SQLite integrity of the catalog and all active snapshots; returns the verified count. */
    public suspend fun verifyIntegrity(): ULong = withContext(dispatcher) {
        mapFfiErrors { ffi.verifyIntegrity() }
    }

    override fun close() {
        ffi.close()
    }

    public companion object {
        /** Supported host contract schema version (`2`). */
        public val contractSchemaVersion: UInt
            get() = contractSchemaVersion()

        /**
         * Opens an installation at [rootDirectory] with optional installed [frequency] ranking and
         * an optional shared [sudachi] morphological analyzer.
         */
        public suspend fun open(
            rootDirectory: String,
            frequency: HostFrequency = HostFrequency.Off,
            sudachi: TachibanaSudachi? = null,
            dispatcher: CoroutineDispatcher = TachibanaIoDispatcher,
        ): TachibanaEngine = acquireNative(dispatcher) {
            val options = HostEngineOptions(frequency = frequency)
            val ffi = if (sudachi != null) {
                FfiEngine.openWithSudachi(rootDirectory, options, sudachi.ffi)
            } else {
                FfiEngine.open(rootDirectory, options)
            }
            TachibanaEngine(ffi = ffi, dispatcher = dispatcher)
        }
    }
}
