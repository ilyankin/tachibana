package io.github.ilyankin.tachibana

import kotlin.test.*
import kotlinx.coroutines.test.runTest

internal suspend fun inStore(block: suspend (String) -> Unit) {
    val directory = createTempDirectory("managed")
    try {
        block(directory)
    } finally {
        deleteDirectoryRecursively(directory)
    }
}

class ManagedClientTest {
    @Test
    fun managedChangesAndReopen() = runTest {
        inStore { dir ->
            Tachibana.open(dir).use { client ->
                assertTrue(client.lookupWords("猫", 0).words.isEmpty())
                val id = client.dictionaries.importBytes(buildTestYomitanZip()).dictionaryId
                assertEquals("猫", client.withResolution("猫", 0) { it.loadFirst()?.term })
                client.dictionaries.setEnabled(id, false)
                assertTrue(client.lookupWords("猫", 0).words.isEmpty())
                client.dictionaries.setEnabled(id, true)
                val reader = client.withReader { it }
                assertFailsWith<IllegalStateException> { reader.lookupWords("猫", 0) }
                TachibanaCatalog.open(dir).use { it.setEnabled(id, false) }
                assertEquals(1, client.lookupWords("猫", 0).words.size)
                client.refresh()
                assertTrue(client.lookupWords("猫", 0).words.isEmpty())
                client.dictionaries.setEnabled(id, true)
            }
            Tachibana.open(dir).use { client ->
                assertEquals("食べる", client.lookupWords("食べました", 0).words.first().term)
            }
        }
    }

    @Test
    fun replacementPinsReaderAndActiveResolution() = runTest {
        inStore { dir ->
            Tachibana.open(dir).use { client ->
                val first = client.dictionaries.importBytes(buildTestYomitanZip())
                client.withReader { reader ->
                    reader.withResolution("猫", 0) { selection ->
                        client.dictionaries.importBytes(buildTestYomitanZip(revision = "2"), first.dictionaryId)
                        client.dictionaries.delete(first.dictionaryId)
                        assertTrue(client.lookupWords("猫", 0).words.isEmpty())
                        assertEquals("猫", selection.loadFirst()?.term)
                        assertNotNull(reader.loadResource(first.snapshotId, "styles.css").bytes)
                    }
                }
            }
        }
    }

    @Test
    fun closeLetsActiveReaderFinish() = runTest {
        inStore { dir ->
            val client = Tachibana.open(dir)
            client.use {
                client.withReader { reader ->
                    client.close()
                    assertFailsWith<IllegalStateException> { client.dictionaries.list() }
                    assertFailsWith<IllegalStateException> { client.lookupWords("猫", 0) }
                    assertTrue(reader.lookupWords("猫", 0).words.isEmpty())
                }
            }
        }
    }
}
