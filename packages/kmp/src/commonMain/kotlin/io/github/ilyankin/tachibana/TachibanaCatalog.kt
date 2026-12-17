package io.github.ilyankin.tachibana

import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.tachibana.ImportProgress
import uniffi.tachibana.ImportRequest
import uniffi.tachibana.InstalledDictionary
import uniffi.tachibana_ffi.FfiCatalog
import uniffi.tachibana_ffi.FfiImportJob

/** Events emitted while importing a Yomitan dictionary archive via [TachibanaCatalog.importFileFlow]. */
public sealed interface ImportEvent {
    /** Progress snapshot read from the lock-free Rust [FfiImportJob]. */
    public data class Progress(public val progress: ImportProgress) : ImportEvent

    /** Final event emitted once the snapshot has been published into the catalog. */
    public data class Completed(public val dictionary: InstalledDictionary) : ImportEvent
}

/**
 * Manages installed Yomitan dictionaries in one directory-backed SQLite catalog.
 *
 * Open sessions keep reading their pinned snapshots while imports and catalog mutations run.
 */
public class TachibanaCatalog internal constructor(
    internal val ffi: FfiCatalog,
    private val dispatcher: CoroutineDispatcher,
) : AutoCloseable, DictionaryOperations {

    override suspend fun list(): List<InstalledDictionary> = withContext(dispatcher) {
        mapFfiErrors { ffi.list() }
    }

    override suspend fun importFile(
        archivePath: String,
        replaceDictionaryId: String?,
        onProgress: (suspend (ImportProgress) -> Unit)?,
        progressInterval: Duration,
    ): InstalledDictionary = runImport(
        onProgress = onProgress,
        progressInterval = progressInterval,
    ) { job ->
        ffi.importFile(archivePath, ImportRequest(replace = replaceDictionaryId), job)
    }

    override suspend fun importBytes(
        archiveBytes: ByteArray,
        replaceDictionaryId: String?,
        onProgress: (suspend (ImportProgress) -> Unit)?,
        progressInterval: Duration,
    ): InstalledDictionary = runImport(
        onProgress = onProgress,
        progressInterval = progressInterval,
    ) { job ->
        ffi.importBytes(archiveBytes, ImportRequest(replace = replaceDictionaryId), job)
    }

    override suspend fun setOrder(dictionaryIds: List<String>): Unit = withContext(dispatcher) {
        mapFfiErrors { ffi.setOrder(dictionaryIds) }
    }

    override suspend fun setEnabled(dictionaryId: String, enabled: Boolean): Unit = withContext(dispatcher) {
        mapFfiErrors { ffi.setEnabled(dictionaryId, enabled) }
    }

    override suspend fun rename(dictionaryId: String, title: String?): Unit = withContext(dispatcher) {
        mapFfiErrors { ffi.rename(dictionaryId, title) }
    }

    override suspend fun delete(dictionaryId: String): Unit = withContext(dispatcher) {
        mapFfiErrors { ffi.delete(dictionaryId) }
    }

    override suspend fun collectGarbage(): Unit = withContext(dispatcher) {
        mapFfiErrors { ffi.collectGarbage() }
    }

    override fun close() {
        ffi.close()
    }

    internal suspend fun runImport(
        onProgress: (suspend (ImportProgress) -> Unit)?,
        progressInterval: Duration,
        run: (FfiImportJob) -> InstalledDictionary,
    ): InstalledDictionary = coroutineScope {
        validateProgressInterval(progressInterval)
        val job = FfiImportJob()
        try {
            var lastEmitted: ImportProgress? = null
            val poller = onProgress?.let { callback ->
                launch {
                    while (isActive) {
                        val current = job.progress()
                        if (current != lastEmitted) {
                            lastEmitted = current
                            callback(current)
                        }
                        delay(progressInterval)
                    }
                }
            }
            val installed = try {
                runCancellable(dispatcher = dispatcher, onCancel = { job.cancel() }) {
                    run(job)
                }
            } finally {
                if (poller != null) withContext(NonCancellable) { poller.cancelAndJoin() }
            }
            if (onProgress != null) {
                val finalProgress = job.progress()
                if (finalProgress != lastEmitted) {
                    onProgress(finalProgress)
                }
            }
            installed
        } finally {
            job.close()
        }
    }

    public companion object {
        public val DEFAULT_PROGRESS_INTERVAL: Duration = 50.milliseconds

        /** Opens or initializes the catalog at [rootDirectory] and cleans up interrupted imports. */
        public suspend fun open(
            rootDirectory: String,
            dispatcher: CoroutineDispatcher = TachibanaIoDispatcher,
        ): TachibanaCatalog = acquireNative(dispatcher) {
            TachibanaCatalog(
                ffi = FfiCatalog.open(rootDirectory),
                dispatcher = dispatcher,
            )
        }
    }
}

internal fun validateProgressInterval(interval: Duration) {
    require(interval.isPositive() && interval.isFinite()) { "progressInterval must be positive and finite" }
}
