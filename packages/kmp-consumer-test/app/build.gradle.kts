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
    buildTypes {
        release {
            signingConfig = signingConfigs.getByName("debug")
            isMinifyEnabled = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "smoke.pro")
        }
    }
}

dependencies {
    implementation("io.github.ilyankin:tachibana-kmp:2.0.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("com.google.errorprone:error_prone_annotations:2.53.0")
}

// A private test directory must contain only the licensed local dictionary.
providers.gradleProperty("smokeAssets").orNull?.let { directory ->
    check(file(directory).list()?.toList() == listOf("system.dic"))
    android.sourceSets.getByName("androidTest").assets.srcDir(directory)
    android.defaultConfig.testInstrumentationRunnerArguments["expectSudachi"] = "true"
}
