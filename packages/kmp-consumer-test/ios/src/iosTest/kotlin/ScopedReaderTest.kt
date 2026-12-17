@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)

package io.github.ilyankin.consumer

import io.github.ilyankin.tachibana.ResolveOptions
import io.github.ilyankin.tachibana.Tachibana
import kotlinx.coroutines.runBlocking
import platform.Foundation.NSFileManager
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSUUID
import kotlin.test.Test
import kotlin.test.assertNull

class ScopedReaderTest {
    @Test
    fun emptyCatalogHasNoFirstWord() = runBlocking {
        val root = NSTemporaryDirectory().trimEnd('/') + "/" + NSUUID().UUIDString
        try {
            Tachibana.open(root).use { client ->
                client.withReader { session ->
                    val text = "🍣猫"
                    val word = session.withResolution(text, text.indexOf('猫'), ResolveOptions(maxWords = 1)) {
                        it.loadFirst()
                    }
                    assertNull(word)
                }
            }
        } finally {
            NSFileManager.defaultManager.removeItemAtPath(root, error = null)
        }
    }
}
