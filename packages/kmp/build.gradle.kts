import dev.oxikt.gradle.plugin.tasks.BuildBindingsTask
import dev.oxikt.gradle.plugin.tasks.CargoBuildTask
import dev.oxikt.gradle.plugin.tasks.GenerateDefFileTask
import org.gradle.api.DefaultTask
import org.gradle.api.GradleException
import org.gradle.api.file.RegularFileProperty
import org.gradle.api.provider.Property
import org.gradle.api.tasks.Input
import org.gradle.api.tasks.InputFile
import org.gradle.api.tasks.OutputFile
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction
import org.gradle.process.ExecOperations
import java.io.ByteArrayOutputStream
import javax.inject.Inject

plugins {
    alias(libs.plugins.kotlin.multiplatform)
    alias(libs.plugins.android.kmp.library)
    alias(libs.plugins.oxikt)
    `maven-publish`
}

group = providers.gradleProperty("GROUP").get()
version = providers.gradleProperty("VERSION_NAME").get()

val isReleaseBuild = providers.gradleProperty("releaseBuild")
    .map { it.equals("true", ignoreCase = true) }
    .orElse(false)

kotlin {
    jvm()

    android {
        namespace = "io.github.ilyankin.tachibana"
        compileSdk = 37
        minSdk = 24
        withHostTest {}
        withDeviceTestBuilder { sourceSetTreeName = "test" }.configure {
            instrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        }
        optimization {
            consumerKeepRules.apply {
                publish = true
                files.add(project.file("consumer-rules.pro"))
            }
        }
    }

    iosArm64()
    iosSimulatorArm64()

    sourceSets {
        commonMain.dependencies {
            implementation(libs.kotlinx.coroutines.core)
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

cargo {
    packageDirectory = layout.projectDirectory.dir("../../crates/tachibana-ffi")
    targetDirectory = layout.projectDirectory.dir("../../target")
}

uniffi {
    generateFromLibrary {
        generateBindingsForExternalCrates = true
    }
}

// The external contract crate owns the settings for its generated records.
tasks.withType<BuildBindingsTask>().configureEach {
    inputs.file(layout.projectDirectory.file("../../uniffi.toml"))
        .withPropertyName("contractBindingsConfig")
        .withPathSensitivity(PathSensitivity.RELATIVE)
}

val rustChannel = providers.fileContents(layout.projectDirectory.file("../../rust-toolchain.toml")).asText.map {
    it.lineSequence().first { line -> line.trimStart().startsWith("channel =") }
        .substringAfter('=').trim().removeSurrounding("\"")
}

// Configure Cargo build flags for Android 16 KB page alignment and iOS deployment target / LTO.
// Pass `-PreleaseBuild=true` (OxiKT's native flag) to build release artifacts for all Android ABIs and iOS.
tasks.withType<CargoBuildTask>().configureEach {
    additionalEnvironment.put("RUSTUP_TOOLCHAIN", rustChannel)
    val taskName = name
    val isAndroid = taskName.contains("Android", ignoreCase = true)
    val isIos = taskName.contains("Ios", ignoreCase = true)

    if (isAndroid) {
        additionalEnvironment.put(
            "RUSTFLAGS",
            isReleaseBuild.map { rel ->
                if (rel) {
                    "-C link-arg=-Wl,-z,max-page-size=16384 -C opt-level=s -C panic=abort"
                } else {
                    "-C link-arg=-Wl,-z,max-page-size=16384"
                }
            },
        )
    }

    if (isIos) {
        additionalEnvironment.put("IPHONEOS_DEPLOYMENT_TARGET", "15.0")
        // Avoid Mach-O common symbols (e.g. zstd's dummy symbol) so `ld -r -exported_symbols_list` hides them too.
        additionalEnvironment.put("CFLAGS", "-fno-common")
        if (isReleaseBuild.get()) {
            // Disable Cargo thin-LTO on iOS staticlib so rustc emits pure Mach-O object files without
            // LLVM 23 bitcode (which Xcode's older LLVM linker cannot parse).
            additionalEnvironment.put("CARGO_PROFILE_RELEASE_LTO", "false")
            additionalEnvironment.put("RUSTFLAGS", "-C opt-level=s -C panic=abort")
        }
    }
}

/**
 * Repackages an iOS Rust staticlib via `ld -r -d -exported_symbols_list` + `strip -x` + `ar rcs`
 * so only UniFFI/FFI entry points are globally exported. This hides bundled SQLite (`_sqlite3_*`)
 * and libzstd (`_ZSTD_*`) symbols from the host app's linker namespace, preventing duplicate-symbol
 * collisions with Room KMP, SQLDelight, or other native libraries.
 */
abstract class IsolateIosStaticLibTask : DefaultTask() {
    @get:Inject
    abstract val execOperations: ExecOperations

    @get:InputFile
    @get:PathSensitive(PathSensitivity.NAME_ONLY)
    abstract val inputStaticLib: RegularFileProperty

    @get:Input
    abstract val applePlatform: Property<String>

    @get:Input
    abstract val minOsVersion: Property<String>

    @get:OutputFile
    abstract val outputStaticLib: RegularFileProperty

    @TaskAction
    fun isolate() {
        val rawLib = inputStaticLib.get().asFile
        val outLib = outputStaticLib.get().asFile
        outLib.parentFile.mkdirs()

        val nmOut = ByteArrayOutputStream()
        execOperations.exec {
            commandLine("nm", "-gU", rawLib.absolutePath)
            standardOutput = nmOut
            // Rust stdlib objects may emit non-fatal warnings under older Apple LLVM when debug/thin-LTO.
            errorOutput = ByteArrayOutputStream()
            isIgnoreExitValue = true
        }

        val exportedSymbols = nmOut.toString(Charsets.UTF_8)
            .lineSequence()
            .mapNotNull { line ->
                val parts = line.trim().split(Regex("\\s+"))
                parts.lastOrNull()?.takeIf { sym ->
                    sym.startsWith("_uniffi_") || sym.startsWith("_ffi_") || sym.startsWith("_UNIFFI_")
                }
            }
            .distinct()
            .sorted()
            .toList()

        if (exportedSymbols.isEmpty()) {
            throw GradleException("No UniFFI/FFI symbols found in ${rawLib.absolutePath}")
        }

        val exportsFile = File(temporaryDir, "exported_symbols.txt")
        exportsFile.writeText(exportedSymbols.joinToString("\n") + "\n")

        val mergedObj = File(temporaryDir, "tachibana_ffi_isolated.o")
        execOperations.exec {
            commandLine(
                "ld", "-r",
                "-arch", "arm64",
                "-platform_version", applePlatform.get(), minOsVersion.get(), minOsVersion.get(),
                "-exported_symbols_list", exportsFile.absolutePath,
                "-all_load", rawLib.absolutePath,
                "-o", mergedObj.absolutePath,
            )
        }

        execOperations.exec {
            commandLine("strip", "-x", mergedObj.absolutePath)
        }

        if (outLib.exists()) {
            outLib.delete()
        }
        execOperations.exec {
            commandLine("ar", "rcs", outLib.absolutePath, mergedObj.absolutePath)
        }

        // Guardrail: fail the build if any SQLite or ZSTD global symbol leaked out.
        val verifyOut = ByteArrayOutputStream()
        execOperations.exec {
            commandLine("nm", "-gU", outLib.absolutePath)
            standardOutput = verifyOut
        }
        val leaked = verifyOut.toString(Charsets.UTF_8)
            .lineSequence()
            .filter { it.contains("_sqlite3_") || it.contains("_ZSTD_") }
            .toList()
        if (leaked.isNotEmpty()) {
            throw GradleException(
                "Isolated iOS staticlib leaked SQLite/ZSTD symbols (${leaked.size}): ${leaked.take(5)}",
            )
        }
    }
}

// Wire iOS staticlib isolation between CargoBuildTask and GenerateDefFileTask for both iOS targets.
afterEvaluate {
    val profileSuffix = if (isReleaseBuild.get()) "Release" else "Debug"
    listOf(
        Triple("IosArm64", "ios", "ios-arm64") to "cargoBuildAarch64AppleIos$profileSuffix",
        Triple("IosSimulatorArm64", "ios-simulator", "ios-simulator-arm64") to "cargoBuildAarch64AppleIosSimulator$profileSuffix",
    ).forEach { (targetSpec, cargoTaskName) ->
        val (suffix, platform, slug) = targetSpec
        if (cargoTaskName !in tasks.names) return@forEach
        val cargoTaskProvider = tasks.named<CargoBuildTask>(cargoTaskName)
        val isolatedOut = layout.buildDirectory.file("isolated-ios/$slug/libtachibana_ffi.a")
        val isolateTask = tasks.register<IsolateIosStaticLibTask>("isolateStaticLibFor$suffix") {
            inputStaticLib.set(cargoTaskProvider.flatMap { it.staticLibraryFile })
            applePlatform.set(platform)
            minOsVersion.set("15.0")
            outputStaticLib.set(isolatedOut)
        }
        tasks.named<GenerateDefFileTask>("generateDefFileFor$suffix").configure {
            staticLibrary.set(isolateTask.flatMap { it.outputStaticLib })
        }
    }
}

publishing {
    publications.withType<MavenPublication>().configureEach {
        pom {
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
