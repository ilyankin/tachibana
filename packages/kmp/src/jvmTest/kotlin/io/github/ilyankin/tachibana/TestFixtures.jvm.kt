package io.github.ilyankin.tachibana

import java.io.File
import java.nio.file.Files

internal actual fun createTempDirectory(prefix: String): String =
    Files.createTempDirectory(prefix).toFile().absolutePath

internal actual fun deleteDirectoryRecursively(path: String) {
    File(path).deleteRecursively()
}
