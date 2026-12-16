plugins {
    id("com.android.library")
    id("androidx.benchmark")
}

val benchMinify = providers.gradleProperty("benchMinify").map(String::toBoolean).getOrElse(false)

val syncKmpFacade = tasks.register<Sync>("syncKmpFacade") {
    from(rootProject.file("../../../../packages/kmp/src/commonMain/kotlin")) {
        exclude("**/IoDispatcher.kt")
    }
    into(layout.buildDirectory.dir("generated/kmp-facade"))
}

android {
    namespace = "io.github.ilyankin.bench.jna033"
    compileSdk = 37

    defaultConfig {
        minSdk = 24
        ndk.abiFilters += listOf("arm64-v8a")
        testInstrumentationRunner = "androidx.benchmark.junit4.AndroidBenchmarkRunner"
        consumerProguardFiles("proguard-rules.pro")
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
        getByName("main") {
            kotlin.directories.add("../../build/gen-jna")
            kotlin.directories.add("../shared-main/kotlin")
            kotlin.directories.add(layout.buildDirectory.dir("generated/kmp-facade").get().asFile.path)
            jniLibs.directories.add("../../build/jniLibs-jna")
        }
        getByName("androidTest") {
            kotlin.directories.add("../shared-bench/kotlin")
            kotlin.directories.add("../../../shared")
        }
    }
}

tasks.configureEach {
    if (name.startsWith("compile") && name.contains("Kotlin")) {
        dependsOn(syncKmpFacade)
    }
}

dependencies {
    implementation("net.java.dev.jna:jna:5.19.1@aar")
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
