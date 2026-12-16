package io.github.ilyankin.tachibana

import android.content.Context
import android.net.Uri
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.withContext
import uniffi.tachibana.ContractErrorCode
import uniffi.tachibana.ImportProgress
import uniffi.tachibana.InstalledDictionary
import java.io.File
import java.io.IOException
import java.io.InputStream

/**
 * Installs a Yomitan ZIP dictionary selected via Android Storage Access Framework (`content://` [uri]).
 *
 * Copies the stream into a temporary file in [Context.getCacheDir] so the ZIP reader can seek, runs
 * [TachibanaCatalog.importFile], and deletes the staging file in `finally`.
 */
public suspend fun TachibanaCatalog.importUri(
    context: Context,
    uri: Uri,
    replaceDictionaryId: String? = null,
    onProgress: (suspend (ImportProgress) -> Unit)? = null,
    progressPollIntervalMs: Long = TachibanaCatalog.DEFAULT_PROGRESS_POLL_MS,
): InstalledDictionary = withStagedArchive(context.cacheDir, { context.contentResolver.openInputStream(uri) }) {
    importFile(it.absolutePath, replaceDictionaryId, onProgress, progressPollIntervalMs)
}

internal suspend fun <T> withStagedArchive(
    cacheDir: File,
    open: () -> InputStream?,
    consume: suspend (File) -> T,
): T {
    // Keep ownership outside the dispatcher switch. Cancellation can discard its return value.
    var staged: File? = null
    try {
        val archive = try {
            withContext(Dispatchers.IO) {
                val file = File.createTempFile("tachibana-import-", ".zip", cacheDir)
                staged = file
                val input = open() ?: throw IOException("Provider returned no stream")
                input.use { source ->
                    file.outputStream().use { sink ->
                        val buffer = ByteArray(64 * 1024)
                        while (true) {
                            ensureActive()
                            val count = source.read(buffer)
                            if (count < 0) break
                            sink.write(buffer, 0, count)
                        }
                    }
                }
                file
            }
        } catch (error: IOException) {
            throw TachibanaException(ContractErrorCode.IO, "Cannot copy dictionary archive", cause = error)
        } catch (error: SecurityException) {
            throw TachibanaException(ContractErrorCode.IO, "Dictionary access denied", cause = error)
        }
        currentCoroutineContext().ensureActive()
        return consume(archive)
    } finally {
        withContext(NonCancellable + Dispatchers.IO) { staged?.delete() }
    }
}

/** Cold [Flow] variant of [importUri] emitting [ImportEvent.Progress] and [ImportEvent.Completed]. */
public fun TachibanaCatalog.importUriFlow(
    context: Context,
    uri: Uri,
    replaceDictionaryId: String? = null,
    progressPollIntervalMs: Long = TachibanaCatalog.DEFAULT_PROGRESS_POLL_MS,
): Flow<ImportEvent> = channelFlow {
    val installed = importUri(
        context = context,
        uri = uri,
        replaceDictionaryId = replaceDictionaryId,
        onProgress = { send(ImportEvent.Progress(it)) },
        progressPollIntervalMs = progressPollIntervalMs,
    )
    send(ImportEvent.Completed(installed))
}
