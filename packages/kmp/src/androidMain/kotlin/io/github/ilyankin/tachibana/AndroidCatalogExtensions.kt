package io.github.ilyankin.tachibana

import kotlin.time.Duration
import android.content.Context
import android.net.Uri
import android.os.CancellationSignal
import android.os.OperationCanceledException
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
import java.nio.channels.OverlappingFileLockException
import java.util.concurrent.TimeUnit

/**
 * Installs a Yomitan ZIP dictionary selected via Android Storage Access Framework (`content://` [uri]).
 *
 * Copies the stream into a temporary file in [Context.getCacheDir] so the ZIP reader can seek, runs
 * [DictionaryOperations.importFile], and deletes the staging file in `finally`.
 */
public suspend fun DictionaryOperations.importUri(
    context: Context,
    uri: Uri,
    replaceDictionaryId: String? = null,
    onProgress: (suspend (ImportProgress) -> Unit)? = null,
    progressInterval: Duration = TachibanaCatalog.DEFAULT_PROGRESS_INTERVAL,
): InstalledDictionary {
    validateProgressInterval(progressInterval)
    if (this is TachibanaDictionaries) {
        return client.accessCatalog(mutate = true) {
            importUri(context, uri, replaceDictionaryId, onProgress, progressInterval)
        }
    }
    return withStagedArchive(
        cacheDir = withContext(Dispatchers.IO) { context.cacheDir },
        open = {
            val signal = CancellationSignal()
            acquireNative(Dispatchers.IO, onCancel = signal::cancel) {
                val descriptor = context.contentResolver.openAssetFileDescriptor(uri, "r", signal)
                    ?: throw IOException("Provider returned no descriptor")
                try {
                    descriptor.createInputStream()
                } catch (failure: Throwable) {
                    descriptor.close()
                    throw failure
                }
            }
        },
    ) {
        importFile(it.absolutePath, replaceDictionaryId, onProgress, progressInterval)
    }
}

internal suspend fun <T> withStagedArchive(
    cacheDir: File,
    open: suspend () -> InputStream?,
    consume: suspend (File) -> T,
): T {
    // Keep ownership outside the dispatcher switch. Cancellation can discard its return value.
    var staged: File? = null
    var output: java.io.FileOutputStream? = null
    try {
        val archive = try {
            withContext(Dispatchers.IO) {
                pruneStagedArchives(cacheDir)
                val file = File.createTempFile("tachibana-import-", ".zip", cacheDir)
                staged = file
                val input = open() ?: throw IOException("Provider returned no stream")
                input.use { source ->
                    // Hold the lock through native import so another process skips this archive.
                    val sink = file.outputStream().also { output = it }
                    sink.channel.lock()
                    val buffer = ByteArray(64 * 1024)
                    while (true) {
                        ensureActive()
                        val count = source.read(buffer)
                        if (count < 0) break
                        sink.write(buffer, 0, count)
                    }
                }
                file
            }
        } catch (error: OperationCanceledException) {
            currentCoroutineContext().ensureActive()
            throw TachibanaException(ContractErrorCode.IO, "Provider cancelled dictionary access", cause = error)
        } catch (error: IOException) {
            throw TachibanaException(ContractErrorCode.IO, "Cannot copy dictionary archive", cause = error)
        } catch (error: SecurityException) {
            throw TachibanaException(ContractErrorCode.IO, "Dictionary access denied", cause = error)
        }
        currentCoroutineContext().ensureActive()
        return consume(archive)
    } finally {
        withContext(NonCancellable + Dispatchers.IO) {
            try {
                output?.close()
            } finally {
                // A failed unlink is retried on a later import.
                staged?.delete()
            }
        }
    }
}

internal fun pruneStagedArchives(cacheDir: File) {
    val cutoff = System.currentTimeMillis() - TimeUnit.DAYS.toMillis(1)
    cacheDir.listFiles().orEmpty().forEach { file ->
        if (!file.name.startsWith("tachibana-import-") || !file.name.endsWith(".zip") ||
            !file.isFile || file.lastModified() >= cutoff
        ) return@forEach
        try {
            file.inputStream().use { input ->
                input.channel.tryLock(0, Long.MAX_VALUE, true)?.use { file.delete() }
            }
        } catch (_: OverlappingFileLockException) {
            // Another import in this process still owns the archive.
        } catch (_: IOException) {
            // Android can reclaim cache files at any time.
        }
    }
}

/** Cold [Flow] variant of [importUri] emitting [ImportEvent.Progress] and [ImportEvent.Completed]. */
public fun DictionaryOperations.importUriFlow(
    context: Context,
    uri: Uri,
    replaceDictionaryId: String? = null,
    progressInterval: Duration = TachibanaCatalog.DEFAULT_PROGRESS_INTERVAL,
): Flow<ImportEvent> = channelFlow {
    val installed = importUri(
        context = context,
        uri = uri,
        replaceDictionaryId = replaceDictionaryId,
        onProgress = { send(ImportEvent.Progress(it)) },
        progressInterval = progressInterval,
    )
    send(ImportEvent.Completed(installed))
}

/** Opens persistent app-private storage excluded from Android Auto Backup. */
public suspend fun Tachibana.Companion.open(
    context: Context,
    options: TachibanaOptions = TachibanaOptions(),
): Tachibana {
    val path = withContext(options.dispatcher) { context.noBackupFilesDir.resolve("tachibana").absolutePath }
    return open(path, options)
}
