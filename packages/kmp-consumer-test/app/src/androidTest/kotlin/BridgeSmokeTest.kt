package io.github.ilyankin.consumer

import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Test

class BridgeSmokeTest {
    @Test
    fun packagedReader() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val target = instrumentation.targetContext
        val assets = instrumentation.context.assets
        val dictionary = java.io.File(target.filesDir, "system.dic")
        try {
            if (InstrumentationRegistry.getArguments().getString("expectSudachi") == "true") {
                assets.open("system.dic").use { source ->
                    dictionary.outputStream().use { source.copyTo(it) }
                }
            }
            BridgeSmoke.run(target)
        } finally {
            dictionary.delete()
        }
    }
}
