import dev.oxikt.gradle.plugin.tasks.MergeLibrariesTask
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

val isReleaseBuild = providers.gradleProperty("releaseBuild")
    .map { it.equals("true", ignoreCase = true) }
    .orElse(false)

val mobileOnly = providers.gradleProperty("mobileOnly").map(String::toBoolean).orElse(false).get()

kotlin {
    @OptIn(org.jetbrains.kotlin.gradle.dsl.abi.ExperimentalAbiValidation::class)
    abiValidation()

    if (!mobileOnly) jvm()

    android {
        namespace = "io.github.ilyankin.tachibana.bindings"
        compileSdk = 37
        minSdk = 24
        optimization {
            consumerKeepRules.apply {
                publish = true
                files.add(project.file("consumer-rules.pro"))
            }
        }
    }

    iosArm64()
    iosSimulatorArm64()

}

cargo {
    packageDirectory = layout.projectDirectory.dir("../../../crates/tachibana-ffi")
    targetDirectory = layout.projectDirectory.dir("../../../target")
}

uniffi {
    generateFromLibrary {
        generateBindingsForExternalCrates = true
    }
}

// The external contract crate owns the settings for its generated records.
tasks.withType<BuildBindingsTask>().configureEach {
    inputs.file(layout.projectDirectory.file("../../../uniffi.toml"))
        .withPropertyName("contractBindingsConfig")
        .withPathSensitivity(PathSensitivity.RELATIVE)
}

val rustChannel = providers.fileContents(layout.projectDirectory.file("../../../rust-toolchain.toml")).asText.map {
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

    val remap = "--remap-path-prefix=${System.getProperty("user.home")}=/build " +
        "--remap-path-prefix=${rootDir.parentFile.parentFile}=/src"
    if (isAndroid) {
        // Keep the symbols in Cargo. Only the debug info is cut, from the copies merged by OxiKT.
        if (isReleaseBuild.get()) additionalEnvironment.put("CARGO_PROFILE_RELEASE_STRIP", "none")
        additionalEnvironment.put(
            "RUSTFLAGS",
            isReleaseBuild.map { rel ->
                if (rel) {
                    // A native stack trace names a library by its build ID, which is how its symbols are found.
                    "$remap -C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,--build-id=sha1 " +
                        "-C opt-level=s -C panic=abort"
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
            additionalEnvironment.put("RUSTFLAGS", "$remap -C opt-level=s -C panic=abort")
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
            commandLine("nm", "-gU", "--no-llvm-bc", rawLib.absolutePath)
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
        // Older Xcode ld -r keeps the __LLVM,__bitcode section of Rust std objects, and nm would parse that rustc
        // bitcode instead of the Mach-O symbol table the linker reads; Xcode 16.4 nm cannot parse LLVM 23 bitcode.
        val verifyOut = ByteArrayOutputStream()
        execOperations.exec {
            commandLine("nm", "-gU", "--no-llvm-bc", outLib.absolutePath)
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

// OxiKT calls nativeMain.kotlin.srcDir(bindingsDir) once per native target, registering the
// generated directory twice. KGP's sourcesJar tasks copy both entries with DuplicatesStrategy.WARN,
// which produces overlapping ZIP central directory offsets under reproducible file ordering.
afterEvaluate {
    val generatedNativeMain = tasks.named<BuildBindingsTask>("buildBindings").flatMap { it.nativeMainDir }
    kotlin.sourceSets.named("nativeMain") {
        kotlin.setSrcDirs(listOf("src/nativeMain/kotlin", generatedNativeMain))
    }
}

// A library AAR includes OxiKT's original JNI files, so their debug info would reach every consumer. The symbol table
// stays: the consumer's build strips the APK copy and saves the names in its native-debug-symbols.zip.
if (isReleaseBuild.get()) {
    val ndk = providers.environmentVariable("ANDROID_NDK_HOME").orElse(
        providers.environmentVariable("ANDROID_HOME").map { "$it/ndk/29.0.14206865" },
    )
    val stripTool = ndk.map { path ->
        File(path, "toolchains/llvm/prebuilt").listFiles().orEmpty()
            .map { it.resolve("bin/llvm-strip") }.single { it.isFile }
    }
    val exec = objects.newInstance(StripTools::class.java)
    tasks.withType<MergeLibrariesTask>().matching { it.name == "mergeUniffiAndroidJniLibs" }.configureEach {
        inputs.file(stripTool)
        doLast {
            outputDirectory.get().asFile.walkTopDown().filter { it.extension == "so" }.forEach { library ->
                exec.operations.exec { commandLine(stripTool.get(), "--strip-debug", library) }
            }
        }
    }

    // CInterop copies build-only .def settings into the manifest. The archive already embeds the static library.
    tasks.withType<Zip>().matching { it.name.endsWith("Cinterop-uniffi-cinteropKlib") }.configureEach {
        filesMatching("default/manifest") {
            filter { line: String ->
                line.takeUnless { it.substringBefore('=') in setOf("headers", "compilerOpts", "libraryPaths") }
            }
        }
    }
}

abstract class StripTools {
    @get:Inject abstract val operations: ExecOperations
}
