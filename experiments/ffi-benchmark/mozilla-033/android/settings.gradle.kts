pluginManagement {
    repositories {
        google()
        gradlePluginPortal()
        mavenCentral()
    }
    plugins {
        id("com.android.library") version providers.gradleProperty("agpVersion").getOrElse("9.3.1")
        id("androidx.benchmark") version "1.5.0"
        id("org.jetbrains.kotlin.jvm") version providers.gradleProperty("kotlinVersion").getOrElse("2.4.21")
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "tachibana-mozilla-033-bench"
include(":jna-033", ":jni-033")
