plugins { id("org.jetbrains.kotlin.multiplatform") }

kotlin {
    listOf(iosArm64(), iosSimulatorArm64()).forEach {
        it.binaries.framework { baseName = "ReaderSmoke" }
    }
    sourceSets {
        commonMain.dependencies { implementation(sdk.tachibana) }
        commonTest.dependencies { implementation(kotlin("test")) }
    }
}
