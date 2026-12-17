package io.github.ilyankin.consumer

import kotlin.test.Test
import kotlin.test.assertTrue

class ReaderTest {
    @Test
    fun callsPackagedNativeLibrary() {
        assertTrue(checkReader())
    }
}
