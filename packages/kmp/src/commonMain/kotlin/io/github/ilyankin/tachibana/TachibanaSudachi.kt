package io.github.ilyankin.tachibana

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.withContext
import uniffi.tachibana_ffi.FfiSudachi
import uniffi.tachibana_ffi.sudachiCompiledIn

/**
 * Loaded Sudachi morphological analyzer backed by a memory-mapped `system.dic` file.
 *
 * Open once from an on-disk `system_*.dic` path (stored in app files/caches, not copied into heap)
 * and share the instance across reopened [TachibanaEngine] handles.
 */
public class TachibanaSudachi internal constructor(
    internal val ffi: FfiSudachi,
) : AutoCloseable {

    override fun close() {
        ffi.close()
    }

    public companion object {
        /** Returns whether this native binary includes the Sudachi engine. */
        public fun isCompiledIn(): Boolean = sudachiCompiledIn()

        /**
         * Opens a Sudachi system dictionary (`system_*.dic`) from [systemDicPath] via read-only `mmap`.
         */
        public suspend fun open(
            systemDicPath: String,
            dispatcher: CoroutineDispatcher = TachibanaIoDispatcher,
        ): TachibanaSudachi = withContext(dispatcher) {
            TachibanaSudachi(mapFfiErrors { FfiSudachi.open(systemDicPath) })
        }
    }
}
