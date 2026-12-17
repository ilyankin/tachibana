package io.github.ilyankin.tachibana

import java.nio.file.Files
import kotlin.test.Test
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class StagingTest {
    @Test
    fun pruneOnlyAbandonedArchives() {
        val dir = Files.createTempDirectory("staging").toFile()
        try {
            fun archive(name: String) = dir.resolve(name).apply { createNewFile() }
            val active = archive("tachibana-import-active.zip")
            val stale = archive("tachibana-import-old.zip")
            val recent = archive("tachibana-import-new.zip")
            val unrelated = archive("user.zip")
            active.outputStream().use { output ->
                output.channel.lock()
                for (file in listOf(active, stale, unrelated)) assertTrue(file.setLastModified(1))
                pruneStagedArchives(dir)
                assertFalse(stale.exists())
                assertTrue(active.exists())
                assertTrue(recent.exists())
                assertTrue(unrelated.exists())
            }
            pruneStagedArchives(dir)
            assertFalse(active.exists())
        } finally {
            dir.deleteRecursively()
        }
    }
}
