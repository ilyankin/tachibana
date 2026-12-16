plugins {
    kotlin("multiplatform")
}

val generatedRoot = rootProject.layout.buildDirectory.dir("generated-oxikt-fixture")

kotlin {
    jvm()
    sourceSets {
        commonMain {
            kotlin.srcDir(generatedRoot.map { it.dir("commonMain/kotlin") })
        }
        jvmMain {
            kotlin.srcDir(generatedRoot.map { it.dir("jvmMain/kotlin") })
            dependencies {
                api("dev.oxikt:runtime-jvm:1.5.0")
                api("net.java.dev.jna:jna:5.19.1")
                api("org.jetbrains.kotlinx:atomicfu:0.33.0")
            }
        }
    }
}
