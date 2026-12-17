pluginManagement {
    repositories {
        google()
        gradlePluginPortal()
        mavenCentral()
    }
    plugins {
        id("com.android.application") version providers.gradleProperty("agpVersion").getOrElse("9.3.1")
        id("com.android.library") version providers.gradleProperty("agpVersion").getOrElse("9.3.1")
        id("androidx.benchmark") version "1.5.0"
        id("org.jetbrains.kotlin.jvm") version providers.gradleProperty("kotlinVersion").getOrElse("2.4.21")
        id("org.jetbrains.kotlin.multiplatform") version providers.gradleProperty("kotlinVersion").getOrElse("2.4.21")
    }
}

dependencyResolutionManagement {
    versionCatalogs {
        create("sdk") {
            val release = java.util.Properties().apply {
                file("../kmp/gradle.properties").inputStream().use { load(it) }
            }
            library("tachibana", release.getProperty("GROUP"), "tachibana-kmp").version(release.getProperty("VERSION_NAME"))
        }
    }
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        exclusiveContent {
            forRepository { maven { url = uri("../kmp/build/bridge-repo") } }
            filter { includeGroup("io.github.ilyankin") }
        }
        google()
        mavenCentral()
    }
}

rootProject.name = "tachibana-consumer-test"
include(":app", ":benchmark")
if (providers.gradleProperty("iosConsumer").isPresent) include(":ios")
