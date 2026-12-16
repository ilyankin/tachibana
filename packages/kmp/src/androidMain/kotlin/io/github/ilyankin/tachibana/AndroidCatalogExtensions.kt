package io.github.ilyankin.tachibana

import android.content.Context
import android.net.Uri
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.withContext
import uniffi.tachibana.ContractErrorCode
import uniffi.tachibana.ImportProgress
import uniffi.tachibana.InstalledDictionary
import java.io.File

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
): InstalledDictionary {
    val stagingFile = withContext(Dispatchers.IO) {
        val tempFile = File.createTempFile("tachibana-import-", ".zip", context.cacheDir)
        try {
            val input = context.contentResolver.openInputStream(uri)
                ?: throw TachibanaException(
                    code = ContractErrorCode.IO,
                    detail = "ContentResolver returned null InputStream for $uri",
                )
            input.use { src ->
                tempFile.outputStream().use { dst ->
                    src.copyTo(dst)
                }
            }
            tempFile
        } catch (err: Throwable) {
            tempFile.delete()
            throw err
        }
    }
    return try {
        importFile(
            archivePath = stagingFile.absolutePath,
            replaceDictionaryId = replaceDictionaryId,
            onProgress = onProgress,
            progressPollIntervalMs = progressPollIntervalMs,
        )
    } finally {
        stagingFile.delete()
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
