plugins { id("com.android.application") }

android {
    namespace = "io.github.ilyankin.consumer"
    compileSdk = 37
    defaultConfig {
        minSdk = 24
        ndk.abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64")
        targetSdk = 37
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
    testBuildType = "release"
    sourceSets {
        getByName("androidTest") {
            // Reuse the benchmark fixture archive so the tap hits the same dictionary data.
            kotlin.directories.add("../../../experiments/ffi-benchmark/shared")
        }
    }
    buildTypes {
        release {
            signingConfig = signingConfigs.getByName("debug")
            // TapOnMainTest links against SDK and coroutines classes by name, so run it with -PappMinify=false.
            isMinifyEnabled = providers.gradleProperty("appMinify").map(String::toBoolean).getOrElse(true)
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "smoke.pro")
        }
    }
}

dependencies {
    implementation("io.github.ilyankin:tachibana-kmp:2.0.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    androidTestImplementation("com.google.errorprone:error_prone_annotations:2.53.0")
}

// A private test directory must contain only the licensed local dictionary.
providers.gradleProperty("smokeAssets").orNull?.let { directory ->
    check(file(directory).list()?.toList() == listOf("system.dic"))
    android.sourceSets.getByName("androidTest").assets.srcDir(directory)
    android.defaultConfig.testInstrumentationRunnerArguments["expectSudachi"] = "true"
}
