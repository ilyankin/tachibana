package io.github.ilyankin.tachibana

import android.content.ContentProvider
import android.content.ContentValues
import android.content.ContextWrapper
import java.io.File
import android.content.res.AssetFileDescriptor
import android.database.Cursor
import android.net.Uri
import android.os.Bundle
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import androidx.test.platform.app.InstrumentationRegistry
import java.io.IOException
import kotlin.concurrent.thread
import kotlin.test.*
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.toList
import uniffi.tachibana.ContractErrorCode

class ArchiveProvider : ContentProvider() {
    override fun onCreate() = true
    override fun getType(uri: Uri) = "application/zip"
    override fun query(uri: Uri, projection: Array<out String>?, selection: String?,
                       selectionArgs: Array<out String>?, sortOrder: String?): Cursor? = null
    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?) = 0
    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?) = 0

    override fun openTypedAssetFile(
        uri: Uri,
        mimeTypeFilter: String,
        opts: Bundle?,
        signal: CancellationSignal?,
    ): AssetFileDescriptor? {
        if (uri.lastPathSegment == "opening") {
            val cancelled = CompletableDeferred<Unit>()
            requireNotNull(signal).setOnCancelListener { cancelled.complete(Unit) }
            started.complete(Unit)
            runBlocking { withTimeout(5000) { cancelled.await() } }
            observedCancel.complete(Unit)
            signal.throwIfCanceled()
        }
        return super.openTypedAssetFile(uri, mimeTypeFilter, opts, signal)
    }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        val action = uri.lastPathSegment!!
        if (action == "denied") throw SecurityException("access revoked")
        val (read, write) = ParcelFileDescriptor.createReliablePipe()
        thread {
            try {
                ParcelFileDescriptor.AutoCloseOutputStream(write).use { stream ->
                    if (action == "broken") {
                        stream.write(42)
                        write.closeWithError("interrupted")
                    } else {
                        if (action == "slow") {
                            stream.write(42)
                            started.complete(Unit)
                            runBlocking { withTimeout(10_000) { resume.await() } }
                        }
                        stream.write(buildTestYomitanZip("SAF", action))
                    }
                }
            } catch (_: IOException) {
                // The cancelled reader may close the pipe before the writer finishes.
            }
        }
        return read
    }

    companion object {
        var started = CompletableDeferred<Unit>()
        var observedCancel = CompletableDeferred<Unit>()
        var resume = CompletableDeferred<Unit>()
    }
}

class ImportUriTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private fun uri(name: String) = Uri.parse("content://io.github.ilyankin.tachibana.test.archive/$name")
    private fun staged() = context.cacheDir.listFiles()!!.filter { it.name.startsWith("tachibana-import-") }

    @Test
    fun managedUriImportSurvivesReopen() = runBlocking {
        val root = File(createTempDirectory("managed-uri"))
        val app = object : ContextWrapper(context) {
            override fun getNoBackupFilesDir(): File = root
        }
        try {
            Tachibana.open(app).use { client ->
                assertTrue(client.lookupWords("猫", 0).words.isEmpty())
                client.dictionaries.importUri(app, uri("managed"))
                assertEquals("猫", client.lookupWords("猫", 0).words.first().term)
            }
            Tachibana.open(root.resolve("tachibana").path).use {
                assertEquals("SAF", it.dictionaries.list().single().title)
            }
        } finally {
            deleteDirectoryRecursively(root.path)
        }
    }

    @Test
    fun closedClientRejectsUriBeforeOpeningProvider() = runBlocking {
        inStore { dir ->
            val client = Tachibana.open(dir)
            client.close()
            assertFailsWith<IllegalStateException> { client.dictionaries.importUri(context, uri("denied")) }
        }
    }

    @Test
    fun cancelWhileOpeningProvider() = runBlocking {
        ArchiveProvider.started = CompletableDeferred()
        ArchiveProvider.observedCancel = CompletableDeferred()
        val dir = createTempDirectory("opening")
        try {
            TachibanaCatalog.open(dir).use { catalog ->
                val task = launch { catalog.importUri(context, uri("opening")) }
                withTimeout(5000) { ArchiveProvider.started.await() }
                task.cancelAndJoin()
                withTimeout(5000) { ArchiveProvider.observedCancel.await() }
                assertTrue(staged().isEmpty())
            }
        } finally {
            deleteDirectoryRecursively(dir)
        }
    }

    @Test
    fun cancelDuringCopy() = runBlocking {
        ArchiveProvider.started = CompletableDeferred()
        ArchiveProvider.resume = CompletableDeferred()
        val dir = createTempDirectory("cancel")
        try {
            TachibanaCatalog.open(dir).use { catalog ->
                val task = launch { catalog.importUri(context, uri("slow")) }
                try {
                    withTimeout(5000) { ArchiveProvider.started.await() }
                    task.cancel()
                } finally {
                    ArchiveProvider.resume.complete(Unit)
                }
                task.join()
                assertTrue(staged().isEmpty())
                assertTrue(catalog.list().isEmpty())
            }
        } finally {
            deleteDirectoryRecursively(dir)
        }
    }

    @Test
    fun missingStreamAndCancellationBeforeImport() = runBlocking {
        val error = assertFailsWith<TachibanaException> {
            withStagedArchive(context.cacheDir, { null }) { fail("missing archive") }
        }
        assertIs<IOException>(error.cause)
        val task = launch {
            val owner = coroutineContext.job
            val stream = object : java.io.ByteArrayInputStream(byteArrayOf(1)) {
                override fun close() {
                    super.close()
                    owner.cancel()
                }
            }
            withStagedArchive(context.cacheDir, { stream }) { fail("cancelled archive") }
        }
        task.join()
        assertTrue(task.isCancelled)
        assertTrue(staged().isEmpty())
    }

    @Test
    fun errorsAndReplacement() = runBlocking {
        val dir = createTempDirectory("provider")
        try {
            TachibanaCatalog.open(dir).use { catalog ->
                for (action in listOf("denied", "broken")) {
                    val error = assertFailsWith<TachibanaException> { catalog.importUri(context, uri(action)) }
                    assertEquals(ContractErrorCode.IO, error.code)
                    assertNotNull(error.cause)
                    assertFalse(error.detail.contains("content://"))
                }
                val old = catalog.importUri(context, uri("old"))
                val events = catalog.importUriFlow(context, uri("new"), old.dictionaryId).toList()
                assertEquals("new", events.filterIsInstance<ImportEvent.Completed>().single().dictionary.revision)
                assertTrue(staged().isEmpty())
            }
        } finally {
            deleteDirectoryRecursively(dir)
        }
    }
}
