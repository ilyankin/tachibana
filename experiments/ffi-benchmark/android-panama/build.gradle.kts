plugins {
    id("com.android.library")
    id("androidx.benchmark")
}

val benchMinify = providers.gradleProperty("benchMinify").map(String::toBoolean).getOrElse(false)

android {
    namespace = "io.github.ilyankin.bench.panama"
    compileSdk = 37

    defaultConfig {
        minSdk = 26
        ndk.abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64")
        testInstrumentationRunner = "androidx.benchmark.junit4.AndroidBenchmarkRunner"
        consumerProguardFiles("proguard-rules.pro")
        providers.gradleProperty("benchmarkSuppressErrors").orNull?.let { value ->
            testInstrumentationRunnerArguments["androidx.benchmark.suppressErrors"] = value
        }
        providers.gradleProperty("tamperSpan").orNull?.let { value ->
            testInstrumentationRunnerArguments["tamperSpan"] = value
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_21
        targetCompatibility = JavaVersion.VERSION_21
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
        getByName("main") {
            java.directories.add("build/generated-panama")
            jniLibs.directories.add("build/jniLibs")
        }
    }
}

dependencies {
    implementation("io.github.vova7878.panama:Core:v0.1.5")
    implementation("androidx.annotation:annotation:1.9.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.11.0")
    androidTestImplementation("androidx.benchmark:benchmark-junit4:1.5.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("com.google.errorprone:error_prone_annotations:2.53.0")
}

providers.gradleProperty("benchmarkAssets").orNull?.let { directory ->
    check(file(directory).list()?.toList() == listOf("system.dic"))
    android.sourceSets.getByName("androidTest").assets.directories.add(directory)
    android.defaultConfig.testInstrumentationRunnerArguments["expectSudachi"] = "true"
}
