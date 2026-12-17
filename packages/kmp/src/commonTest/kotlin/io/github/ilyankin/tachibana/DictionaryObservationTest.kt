package io.github.ilyankin.tachibana

import kotlin.test.*
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.flow.last
import kotlinx.coroutines.flow.produceIn
import kotlinx.coroutines.test.runTest

class DictionaryObservationTest {
    @Test
    fun observesManagedAndExternalChangesUntilClose() = runTest {
        inStore { dir ->
            Tachibana.open(dir).use { client ->
                val changes = client.dictionaries.observe().produceIn(this)
                assertTrue(changes.receive().isEmpty())
                val event = client.dictionaries.importBytesFlow(
                    buildTestYomitanZip(),
                    progressInterval = 100.milliseconds,
                ).last() as ImportEvent.Completed
                val id = event.dictionary.dictionaryId
                assertEquals(id, changes.receive().single().dictionaryId)
                client.refresh()
                client.dictionaries.rename(id, "New")
                assertEquals("New", changes.receive().single().customTitle)
                TachibanaCatalog.open(dir).use { it.delete(id) }
                client.refresh()
                assertTrue(changes.receive().isEmpty())
                client.close()
                assertTrue(changes.receiveCatching().isClosed)
            }
        }
    }

    @Test
    fun rejectsInvalidIntervalsBeforeImport() = runTest {
        inStore { dir ->
            Tachibana.open(dir).use { client ->
                for (interval in listOf(Duration.ZERO, (-1).milliseconds, Duration.INFINITE)) {
                    assertFailsWith<IllegalArgumentException> {
                        client.dictionaries.importBytes(buildTestYomitanZip(), progressInterval = interval)
                    }
                }
                assertTrue(client.dictionaries.list().isEmpty())
            }
        }
    }
}
