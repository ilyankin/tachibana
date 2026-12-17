package io.github.ilyankin.tachibana

import kotlin.time.Duration
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.channelFlow
import uniffi.tachibana.ImportProgress
import uniffi.tachibana.InstalledDictionary

/** Dictionary operations shared by a standalone catalog and a managed client. */
public sealed interface DictionaryOperations {
    /** Lists all installed dictionaries in lookup priority order. */
    public suspend fun list(): List<InstalledDictionary>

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
        progressInterval: Duration = TachibanaCatalog.DEFAULT_PROGRESS_INTERVAL,
    ): InstalledDictionary

    /** Installs a Yomitan ZIP archive from in-memory [archiveBytes]. */
    public suspend fun importBytes(
        archiveBytes: ByteArray,
        replaceDictionaryId: String? = null,
        onProgress: (suspend (ImportProgress) -> Unit)? = null,
        progressInterval: Duration = TachibanaCatalog.DEFAULT_PROGRESS_INTERVAL,
    ): InstalledDictionary

    /** Cold [Flow] streaming [ImportEvent.Progress] updates and a terminal [ImportEvent.Completed]. */
    public fun importFileFlow(
        archivePath: String,
        replaceDictionaryId: String? = null,
        progressInterval: Duration = TachibanaCatalog.DEFAULT_PROGRESS_INTERVAL,
    ): Flow<ImportEvent> = channelFlow {
        val installed = importFile(
            archivePath = archivePath,
            replaceDictionaryId = replaceDictionaryId,
            onProgress = { send(ImportEvent.Progress(it)) },
            progressInterval = progressInterval,
        )
        send(ImportEvent.Completed(installed))
    }

    /** Cold [Flow] streaming [ImportEvent.Progress] updates for in-memory [archiveBytes]. */
    public fun importBytesFlow(
        archiveBytes: ByteArray,
        replaceDictionaryId: String? = null,
        progressInterval: Duration = TachibanaCatalog.DEFAULT_PROGRESS_INTERVAL,
    ): Flow<ImportEvent> = channelFlow {
        val installed = importBytes(
            archiveBytes = archiveBytes,
            replaceDictionaryId = replaceDictionaryId,
            onProgress = { send(ImportEvent.Progress(it)) },
            progressInterval = progressInterval,
        )
        send(ImportEvent.Completed(installed))
    }

    /** Sets lookup priority order; [dictionaryIds] must include every installed dictionary ID once. */
    public suspend fun setOrder(dictionaryIds: List<String>): Unit

    /** Enables or disables [dictionaryId] for subsequent sessions. */
    public suspend fun setEnabled(dictionaryId: String, enabled: Boolean): Unit

    /** Sets or clears (`null`) the user-visible display title for [dictionaryId]. */
    public suspend fun rename(dictionaryId: String, title: String?): Unit

    /** Removes [dictionaryId] from the catalog and deletes its snapshot files. */
    public suspend fun delete(dictionaryId: String): Unit

    /** Reclaims replaced snapshots and leftovers from interrupted imports. */
    public suspend fun collectGarbage(): Unit
}

/** Managed dictionary changes invalidate the client's cached session. */
public class TachibanaDictionaries internal constructor(internal val client: Tachibana) : DictionaryOperations {
    /**
     * Emits the current list and subsequent distinct states until the client closes.
     * Changes can coalesce. Call [Tachibana.refresh] after changes made by another client.
     */
    public fun observe(): Flow<List<InstalledDictionary>> = client.observeCatalog()

    override suspend fun list(): List<InstalledDictionary> =
        client.accessCatalog(mutate = false) { list() }

    override suspend fun importFile(
        archivePath: String,
        replaceDictionaryId: String?,
        onProgress: (suspend (ImportProgress) -> Unit)?,
        progressInterval: Duration,
    ): InstalledDictionary =
        client.accessCatalog(mutate = true) {
            importFile(archivePath, replaceDictionaryId, onProgress, progressInterval)
        }

    override suspend fun importBytes(
        archiveBytes: ByteArray,
        replaceDictionaryId: String?,
        onProgress: (suspend (ImportProgress) -> Unit)?,
        progressInterval: Duration,
    ): InstalledDictionary =
        client.accessCatalog(mutate = true) {
            importBytes(archiveBytes, replaceDictionaryId, onProgress, progressInterval)
        }

    override suspend fun setOrder(dictionaryIds: List<String>): Unit =
        client.accessCatalog(mutate = true) { setOrder(dictionaryIds) }

    override suspend fun setEnabled(dictionaryId: String, enabled: Boolean): Unit =
        client.accessCatalog(mutate = true) { setEnabled(dictionaryId, enabled) }

    override suspend fun rename(dictionaryId: String, title: String?): Unit =
        client.accessCatalog(mutate = true) { rename(dictionaryId, title) }

    override suspend fun delete(dictionaryId: String): Unit =
        client.accessCatalog(mutate = true) { delete(dictionaryId) }

    override suspend fun collectGarbage(): Unit =
        client.accessCatalog(mutate = false) { collectGarbage() }
}
