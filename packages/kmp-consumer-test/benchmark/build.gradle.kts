plugins {
    id("com.android.library")
    id("androidx.benchmark")
}

val benchMinify = providers.gradleProperty("benchMinify").map(String::toBoolean).getOrElse(false)

android {
    namespace = "io.github.ilyankin.consumer.benchmark"
    compileSdk = 37

    defaultConfig {
        minSdk = 24
        ndk.abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64")
        testInstrumentationRunner = "androidx.benchmark.junit4.AndroidBenchmarkRunner"
        providers.gradleProperty("benchmarkSuppressErrors").orNull?.let { value ->
            testInstrumentationRunnerArguments["androidx.benchmark.suppressErrors"] = value
        }
        providers.gradleProperty("tamperSpan").orNull?.let { value ->
            testInstrumentationRunnerArguments["tamperSpan"] = value
        }
    }

    testBuildType = "release"
    buildTypes {
        debug {
            isMinifyEnabled = false
        }
        release {
            isDefault = true
            isMinifyEnabled = benchMinify
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }

    sourceSets {
        getByName("androidTest") {
            kotlin.directories.add("../../../experiments/ffi-benchmark/shared")
        }
    }
}

dependencies {
    implementation("io.github.ilyankin:tachibana-kmp:2.0.0")
    androidTestImplementation("androidx.benchmark:benchmark-junit4:1.5.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("com.google.errorprone:error_prone_annotations:2.53.0")
}

// Optional private directory containing only a licensed local Sudachi system.dic.
providers.gradleProperty("benchmarkAssets").orNull?.let { directory ->
    check(file(directory).list()?.toList() == listOf("system.dic"))
    android.sourceSets.getByName("androidTest").assets.directories.add(directory)
    android.defaultConfig.testInstrumentationRunnerArguments["expectSudachi"] = "true"
}
