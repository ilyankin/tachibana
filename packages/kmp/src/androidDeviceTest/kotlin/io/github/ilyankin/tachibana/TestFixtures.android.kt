package io.github.ilyankin.tachibana

import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.UUID

internal actual fun createTempDirectory(prefix: String): String =
    File(InstrumentationRegistry.getInstrumentation().targetContext.cacheDir, "$prefix-${UUID.randomUUID()}")
        .apply { check(mkdir()) }.absolutePath

internal actual fun deleteDirectoryRecursively(path: String) {
    File(path).deleteRecursively()
}
