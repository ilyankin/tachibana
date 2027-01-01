plugins {
    id("org.jetbrains.dokka") version "2.3.0"
    alias(libs.plugins.kotlin.multiplatform)
    alias(libs.plugins.android.kmp.library)
    alias(libs.plugins.oxikt) apply false
    `maven-publish`
}

allprojects {
    group = providers.gradleProperty("GROUP").get()
    version = providers.gradleProperty("VERSION_NAME").get()

    // Without a target the bytecode follows the JDK of the build machine, and apps on an older JDK cannot read it.
    tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinJvmCompile>().configureEach {
        compilerOptions.jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }

    tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinNativeCompile>().configureEach {
        compilerOptions.freeCompilerArgs.add("-Xklib-relative-path-base=${rootDir.absolutePath}")
    }

    pluginManager.withPlugin("maven-publish") {
        val apiGuide = tasks.register<Jar>("apiGuide") {
            archiveClassifier.set("javadoc")
            from(rootProject.file("README.md"))
            from(rootProject.tasks.named("dokkaGeneratePublicationHtml"))
            from("api")
        }
        publishing {
            publications.withType<MavenPublication>().configureEach {
                artifact(apiGuide)
                pom {
                    developers {
                        developer {
                            id.set("ilyankin")
                            name.set("ilyankin")
                            url.set("https://github.com/ilyankin")
                        }
                    }
                    scm {
                        url.set("https://github.com/ilyankin/tachibana")
                        connection.set("scm:git:https://github.com/ilyankin/tachibana.git")
                        developerConnection.set("scm:git:ssh://git@github.com/ilyankin/tachibana.git")
                    }
                    name.set("Tachibana KMP")
                    description.set("Kotlin Multiplatform bridge for Tachibana offline Japanese dictionary engine")
                    url.set("https://github.com/ilyankin/tachibana")
                    licenses {
                        license {
                            name.set("MIT OR Apache-2.0")
                            url.set("https://github.com/ilyankin/tachibana")
                        }
                    }
                }
            }
            repositories {
                maven {
                    name = "BridgeTest"
                    url = rootProject.layout.buildDirectory.dir("bridge-repo").get().asFile.toURI()
                }
                val ghUser = providers.gradleProperty("gpr.user")
                    .orElse(providers.environmentVariable("GITHUB_ACTOR"))
                val ghToken = providers.gradleProperty("gpr.key")
                    .orElse(providers.environmentVariable("GITHUB_TOKEN"))
                if (ghUser.isPresent && ghToken.isPresent) {
                    maven {
                        name = "GitHubPackages"
                        url = uri("https://maven.pkg.github.com/ilyankin/tachibana")
                        credentials {
                            username = ghUser.get()
                            password = ghToken.get()
                        }
                    }
                }
            }
        }
    }
}

val mobileOnly = providers.gradleProperty("mobileOnly").map(String::toBoolean).orElse(false).get()

kotlin {
    explicitApi()
    @OptIn(org.jetbrains.kotlin.gradle.dsl.abi.ExperimentalAbiValidation::class)
    abiValidation()

    if (!mobileOnly) jvm()

    android {
        namespace = "io.github.ilyankin.tachibana"
        compileSdk = 37
        minSdk = 24
        if (!mobileOnly) withHostTest {}
        withDeviceTestBuilder { sourceSetTreeName = "test" }.configure {
            instrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        }
    }

    iosArm64()
    iosSimulatorArm64()

    sourceSets {
        commonMain.dependencies {
            api(project(":tachibana-bindings"))
            api(libs.kotlinx.coroutines.core)
        }
        getByName("androidDeviceTest").dependencies {
            implementation("androidx.test:runner:1.7.0")
        }
        commonTest.dependencies {
            implementation(kotlin("test"))
            implementation(libs.kotlinx.coroutines.test)
        }
    }
}

if (!mobileOnly) {
    // Android host tests execute Android bindings on the host JVM. Supply only the matching
    // native resources from JVM artifacts, keeping their duplicate Kotlin classes off the classpath.
    val hostRuntime = configurations.named("jvmRuntimeClasspath")
    val hostLibraries = tasks.register<Sync>("extractHostLibraries") {
        dependsOn(hostRuntime)
        from(hostRuntime.map { files ->
            files.filter { it.extension == "jar" }.map { zipTree(it) }
        })
        include("**/*.dylib", "**/*.jnilib", "**/*.so", "**/*.dll")
        includeEmptyDirs = false
        into(layout.buildDirectory.dir("host-libraries"))
    }
    afterEvaluate {
        tasks.named<Test>("testAndroidHostTest") {
            classpath += files(hostLibraries)
        }
    }
}

dokka {
    dokkaPublications.html {
        moduleName.set("Tachibana KMP")
        offlineMode.set(true)
    }
}
