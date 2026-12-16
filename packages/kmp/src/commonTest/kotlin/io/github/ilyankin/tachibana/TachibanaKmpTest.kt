package io.github.ilyankin.tachibana

import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.test.runTest
import uniffi.tachibana.ContractErrorCode
import uniffi.tachibana.ImportPhase
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

class TachibanaKmpTest {
    @Test
    fun schemaVersionAndSudachiCapability() = runTest {
        assertEquals(2u, TachibanaEngine.contractSchemaVersion)
        assertTrue(TachibanaSudachi.isCompiledIn())

        val err = assertFailsWith<TachibanaException> {
            TachibanaSudachi.open("/nonexistent/tachibana/system.dic")
        }
        assertEquals(ContractErrorCode.CONTEXT_ANALYSIS, err.code)
        assertTrue(err.detail.isNotEmpty())
    }

    @Test
    fun catalogImportFlowConflictAndManagement() = runTest {
        val dir = createTempDirectory("tachibana-kmp-catalog")
        try {
            TachibanaCatalog.open(dir).use { catalog ->
                assertTrue(catalog.list().isEmpty())

                val events = catalog.importBytesFlow(buildTestYomitanZip("KmpDict", "rev-1")).toList()
                val completed = events.filterIsInstance<ImportEvent.Completed>().single().dictionary
                assertEquals("KmpDict", completed.title)
                assertEquals(2uL, completed.entryCount)
                assertTrue(
                    events.filterIsInstance<ImportEvent.Progress>()
                        .any { it.progress.phase == ImportPhase.DONE },
                )

                val conflictErr = assertFailsWith<TachibanaException> {
                    catalog.importBytes(buildTestYomitanZip("KmpDict", "rev-2"))
                }
                assertEquals(ContractErrorCode.ALREADY_INSTALLED, conflictErr.code)
                val conflict = assertNotNull(conflictErr.conflict)
                assertEquals(completed.dictionaryId, conflict.dictionaryId)
                assertEquals("rev-1", conflict.revision)
                assertEquals("rev-2", conflict.archiveRevision)

                val replaced = catalog.importBytes(
                    archiveBytes = buildTestYomitanZip("KmpDict", "rev-2"),
                    replaceDictionaryId = completed.dictionaryId,
                )
                assertEquals(completed.dictionaryId, replaced.dictionaryId)
                assertEquals("rev-2", replaced.revision)

                catalog.rename(completed.dictionaryId, "Custom Name")
                catalog.setEnabled(completed.dictionaryId, false)
                catalog.setOrder(listOf(completed.dictionaryId))

                val listed = catalog.list()
                assertEquals(1, listed.size)
                assertEquals("Custom Name", listed[0].customTitle)
                assertFalse(listed[0].enabled)

                catalog.collectGarbage()
                catalog.delete(completed.dictionaryId)
                assertTrue(catalog.list().isEmpty())
            }
        } finally {
            deleteDirectoryRecursively(dir)
        }
    }

    @Test
    fun readerV2LazyEagerResourcesAndHandleLifecycle() = runTest {
        val dir = createTempDirectory("tachibana-kmp-reader")
        try {
            val installed = TachibanaCatalog.open(dir).use { catalog ->
                catalog.importBytes(buildTestYomitanZip("ReaderDict", "1"))
            }

            TachibanaEngine.open(dir).use { engine ->
                assertTrue(engine.verifyIntegrity() >= 1uL)

                engine.session().use { session ->
                    assertEquals(1, session.dictionaries.size)
                    assertFalse(session.hasContextAnalyzer)
                    assertFalse(session.hasFrequencyDictionary)

                    val text = "昨日、食べました。"
                    val tapPosition = 3u // UTF-16 offset of 食

                    val eager = session.lookupWords(text = text, position = tapPosition)
                    assertTrue(eager.words.isNotEmpty())
                    assertEquals("食べる", eager.words[0].term)

                    val releasedId = session.resolve(text = text, position = tapPosition).use { handle ->
                        assertEquals(eager.decision, handle.decision)
                        assertEquals("食べる", handle.words[0].term)

                        val loaded = handle.loadWords(handle.words.take(1))
                        assertEquals(1, loaded.words.size)
                        assertEquals(eager.words[0], loaded.words[0].details)
                        handle.resolutionId
                    }

                    // Closing ResolutionHandle released the handle on the owning session.
                    val stale = assertFailsWith<TachibanaException> {
                        session.loadSelected(releasedId, emptyList())
                    }
                    assertEquals(ContractErrorCode.STALE_RESOLUTION, stale.code)

                    // 40 sequential resolves exceed the 32-handle cap if handles leak.
                    repeat(40) {
                        session.resolve(text = text, position = tapPosition).use { handle ->
                            assertTrue(handle.words.isNotEmpty())
                        }
                    }

                    // Metadata, tags, resources, analyzeText, and low-level lookups.
                    val meta = session.metadata(installed.snapshotId)
                    assertEquals("ReaderDict", meta.metadata.title)

                    val tags = session.tags(installed.snapshotId)
                    assertEquals(1, tags.tags.size)
                    assertEquals("v1", tags.tags[0].name)

                    val css = session.loadResource(installed.snapshotId, "styles.css")
                    assertEquals(".entry { color: black; }", css.bytes?.decodeToString())

                    val analysis = session.analyzeText("猫")
                    assertTrue(analysis.tokens.isEmpty())

                    val exact = session.lookupExact("猫")
                    assertEquals(1, exact.hits.size)
                    assertEquals("猫", exact.hits[0].term)

                    val at = session.lookupAt("猫と犬", 0u)
                    assertEquals(1, at.hits.size)
                    assertEquals("猫", at.hits[0].hit.term)
                }
            }
        } finally {
            deleteDirectoryRecursively(dir)
        }
    }
}
