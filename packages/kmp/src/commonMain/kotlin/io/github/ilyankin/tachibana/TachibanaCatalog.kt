package io.github.ilyankin.tachibana

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.channelFlow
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
) : AutoCloseable {

    /** Lists all installed dictionaries in lookup priority order. */
    public suspend fun list(): List<InstalledDictionary> = withContext(dispatcher) {
        mapFfiErrors { ffi.list() }
    }

    /**
     * Installs a Yomitan ZIP archive from [archivePath] on disk.
     *
     * Cancellation is cooperative. If publication wins the race, refresh the catalog with [list].
     * When [replaceDictionaryId] is null and the dictionary title is already
     * installed, throws [TachibanaException] with `code == ContractErrorCode.ALREADY_INSTALLED` and
     * a populated [TachibanaException.conflict].
     */
    public suspend fun importFile(
        archivePath: String,
        replaceDictionaryId: String? = null,
        onProgress: (suspend (ImportProgress) -> Unit)? = null,
        progressPollIntervalMs: Long = DEFAULT_PROGRESS_POLL_MS,
    ): InstalledDictionary = runImport(
        onProgress = onProgress,
        progressPollIntervalMs = progressPollIntervalMs,
    ) { job ->
        ffi.importFile(archivePath, ImportRequest(replace = replaceDictionaryId), job)
    }

    /** Installs a Yomitan ZIP archive from in-memory [archiveBytes]. */
    public suspend fun importBytes(
        archiveBytes: ByteArray,
        replaceDictionaryId: String? = null,
        onProgress: (suspend (ImportProgress) -> Unit)? = null,
        progressPollIntervalMs: Long = DEFAULT_PROGRESS_POLL_MS,
    ): InstalledDictionary = runImport(
        onProgress = onProgress,
        progressPollIntervalMs = progressPollIntervalMs,
    ) { job ->
        ffi.importBytes(archiveBytes, ImportRequest(replace = replaceDictionaryId), job)
    }

    /** Cold [Flow] streaming [ImportEvent.Progress] updates and a terminal [ImportEvent.Completed]. */
    public fun importFileFlow(
        archivePath: String,
        replaceDictionaryId: String? = null,
        progressPollIntervalMs: Long = DEFAULT_PROGRESS_POLL_MS,
    ): Flow<ImportEvent> = channelFlow {
        val installed = importFile(
            archivePath = archivePath,
            replaceDictionaryId = replaceDictionaryId,
            onProgress = { send(ImportEvent.Progress(it)) },
            progressPollIntervalMs = progressPollIntervalMs,
        )
        send(ImportEvent.Completed(installed))
    }

    /** Cold [Flow] streaming [ImportEvent.Progress] updates for in-memory [archiveBytes]. */
    public fun importBytesFlow(
        archiveBytes: ByteArray,
        replaceDictionaryId: String? = null,
        progressPollIntervalMs: Long = DEFAULT_PROGRESS_POLL_MS,
    ): Flow<ImportEvent> = channelFlow {
        val installed = importBytes(
            archiveBytes = archiveBytes,
            replaceDictionaryId = replaceDictionaryId,
            onProgress = { send(ImportEvent.Progress(it)) },
            progressPollIntervalMs = progressPollIntervalMs,
        )
        send(ImportEvent.Completed(installed))
    }

    /** Sets lookup priority order; [dictionaryIds] must include every installed dictionary ID once. */
    public suspend fun setOrder(dictionaryIds: List<String>): Unit = withContext(dispatcher) {
        mapFfiErrors { ffi.setOrder(dictionaryIds) }
    }

    /** Enables or disables [dictionaryId] for subsequent sessions. */
    public suspend fun setEnabled(dictionaryId: String, enabled: Boolean): Unit = withContext(dispatcher) {
        mapFfiErrors { ffi.setEnabled(dictionaryId, enabled) }
    }

    /** Sets or clears (`null`) the user-visible display title for [dictionaryId]. */
    public suspend fun rename(dictionaryId: String, title: String?): Unit = withContext(dispatcher) {
        mapFfiErrors { ffi.rename(dictionaryId, title) }
    }

    /** Removes [dictionaryId] from the catalog and deletes its snapshot files. */
    public suspend fun delete(dictionaryId: String): Unit = withContext(dispatcher) {
        mapFfiErrors { ffi.delete(dictionaryId) }
    }

    /** Reclaims replaced snapshots and leftovers from interrupted imports. */
    public suspend fun collectGarbage(): Unit = withContext(dispatcher) {
        mapFfiErrors { ffi.collectGarbage() }
    }

    override fun close() {
        ffi.close()
    }

    internal suspend fun runImport(
        onProgress: (suspend (ImportProgress) -> Unit)?,
        progressPollIntervalMs: Long,
        run: (FfiImportJob) -> InstalledDictionary,
    ): InstalledDictionary = coroutineScope {
        require(progressPollIntervalMs > 0L) { "progressPollIntervalMs must be positive" }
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
                        delay(progressPollIntervalMs)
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
        public const val DEFAULT_PROGRESS_POLL_MS: Long = 50L

        /** Opens or initializes the catalog at [rootDirectory] and cleans up interrupted imports. */
        public suspend fun open(
            rootDirectory: String,
            dispatcher: CoroutineDispatcher = TachibanaIoDispatcher,
        ): TachibanaCatalog = withContext(dispatcher) {
            TachibanaCatalog(
                ffi = mapFfiErrors { FfiCatalog.open(rootDirectory) },
                dispatcher = dispatcher,
            )
        }
    }
}
