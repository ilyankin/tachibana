@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)

package io.github.ilyankin.tachibana

import platform.Foundation.NSFileManager
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSUUID

internal actual fun createTempDirectory(prefix: String): String {
    val base = NSTemporaryDirectory().trimEnd('/')
    val dir = "$base/$prefix-${NSUUID().UUIDString}"
    val ok = NSFileManager.defaultManager.createDirectoryAtPath(
        path = dir,
        withIntermediateDirectories = true,
        attributes = null,
        error = null,
    )
    check(ok) { "Failed to create temporary directory at $dir" }
    return dir
}

internal actual fun deleteDirectoryRecursively(path: String) {
    NSFileManager.defaultManager.removeItemAtPath(path, error = null)
}
