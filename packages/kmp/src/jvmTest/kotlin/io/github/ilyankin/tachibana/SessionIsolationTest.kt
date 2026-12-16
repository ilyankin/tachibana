package io.github.ilyankin.tachibana

import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlin.test.*

class SessionIsolationTest {
    @Test
    fun simultaneousRequestsHaveDifferentEngineWideIds() = runBlocking {
        val dir = createTempDirectory("isolation")
        try {
            TachibanaCatalog.open(dir).use { it.importBytes(buildTestYomitanZip("Isolation", "1")) }
            TachibanaEngine.open(dir).use { engine ->
                engine.session().use { a ->
                    engine.session().use { b ->
                        val first = async { a.lookupExact("猫").requestId }
                        val second = async { b.lookupExact("猫").requestId }
                        assertNotEquals(first.await(), second.await())
                        // Simulate a cancellation arriving just before native registration.
                        a.ffi.cancel(3uL)
                        val error = assertFailsWith<TachibanaException> { a.lookupExact("猫") }
                        assertEquals(uniffi.tachibana.ContractErrorCode.CANCELLED, error.code)
                        assertEquals(4uL, b.lookupExact("猫").requestId)
                    }
                }
            }
        } finally {
            deleteDirectoryRecursively(dir)
        }
    }
}
