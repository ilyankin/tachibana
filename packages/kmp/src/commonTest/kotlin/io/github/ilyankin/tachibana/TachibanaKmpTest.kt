package io.github.ilyankin.tachibana

import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.test.runTest
import uniffi.tachibana.ContractErrorCode
import uniffi.tachibana.CoordinateUnit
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

                engine.withSession { session ->
                    assertEquals(1, session.dictionaries.size)
                    assertFalse(session.hasContextAnalyzer)
                    assertFalse(session.hasFrequencyDictionary)

                    val text = "昨日、食べました。"
                    val tapPosition = text.indexOf('食')
                    val options = ResolveOptions(maxWords = 1)
                    assertFailsWith<IllegalArgumentException> { ResolveOptions(maxWords = 0) }
                    assertFailsWith<IllegalArgumentException> { session.resolve(text, -1) }
                    assertFailsWith<IllegalArgumentException> { session.lookupWords(text, -1) }
                    assertFailsWith<IllegalArgumentException> { session.lookupExact("猫", -1) }
                    assertFailsWith<TachibanaException> { session.lookupWords("🍣食べました", 1) }
                    val utf8 = session.lookupWords("🍣食べました", 4, options, CoordinateUnit.UTF8_BYTES)
                    session.withResolution("🍣食べました", 2, options) {
                        assertEquals(utf8.words.single(), it.loadFirst())
                    }
                    session.withResolution("🛸", 0) { assertEquals(null, it.loadFirst()) }

                    val eager = session.lookupWords(text = text, position = tapPosition)
                    assertTrue(eager.words.isNotEmpty())
                    assertEquals("食べる", eager.words[0].term)

                    val released = session.withResolution(text, tapPosition) { handle ->
                        assertEquals(eager.decision, handle.decision)
                        assertEquals("食べる", handle.words[0].term)

                        val loaded = handle.loadWords(handle.words.take(1))
                        assertEquals(1, loaded.size)
                        assertEquals(eager.words[0], loaded[0].details)
                        assertEquals(eager.words.first(), handle.load(handle.words.first()))
                        assertEquals(eager.words, handle.loadAll().map { it.details })
                        handle
                    }

                    // Closing ResolutionHandle released the handle on the owning session.
                    val stale = assertFailsWith<TachibanaException> {
                        released.loadAll()
                    }
                    assertEquals(ContractErrorCode.STALE_RESOLUTION, stale.code)

                    // 40 sequential resolves exceed the 32-handle cap if handles leak.
                    repeat(40) {
                        assertFailsWith<IllegalStateException> {
                            session.withResolution(text, tapPosition) { error("reader failed") }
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

                    val at = session.lookupAt("猫と犬", 0)
                    assertEquals(1, at.hits.size)
                    assertEquals("猫", at.hits[0].hit.term)
                }
            }
        } finally {
            deleteDirectoryRecursively(dir)
        }
    }
}
