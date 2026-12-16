# Tachibana KMP (`io.github.ilyankin:tachibana-kmp`)

Kotlin Multiplatform bridge for [Tachibana](../../README.md) targeting Android, iOS (`iosArm64`, `iosSimulatorArm64`),
and JVM. Powered by [`crates/tachibana-ffi`](../../crates/tachibana-ffi) (UniFFI `0.32.0`) and
[OxiKT](https://github.com/UbiqueInnovation/oxikt) `1.5.0`.

## Requirements

| Component | Version |
|---|---|
| Kotlin Multiplatform | `2.4.21` |
| Android Gradle Plugin | `9.3.1` (`com.android.kotlin.multiplatform.library`) |
| Android `compileSdk` / `minSdk` | `37` (required by `dev.oxikt:runtime-android:1.5.0`) / `24` |
| Gradle | `9.7.1` (included via `./gradlew`) |
| iOS deployment target | `15.0` |
| Rust toolchain | `1.100.0` (from root `rust-toolchain.toml`) |

## Build, test, and publish

Run commands from `packages/kmp/`:

```sh
# Run on macOS with an iOS Simulator and a connected Android device.
./gradlew jvmTest testAndroidHostTest iosSimulatorArm64Test connectedAndroidDeviceTest checkKotlinAbi

# Release build and local Maven publication for Android (arm64-v8a, armeabi-v7a, x86_64), iOS, and KMP metadata
./gradlew -PmobileOnly=true -PreleaseBuild=true \
  publishKotlinMultiplatformPublicationToMavenLocal \
  publishAndroidPublicationToMavenLocal \
  publishIosArm64PublicationToMavenLocal \
  publishIosSimulatorArm64PublicationToMavenLocal
```

To publish to GitHub Packages, set `GITHUB_ACTOR` and `GITHUB_TOKEN` (or Gradle properties `gpr.user` and `gpr.key`)
and run the matching `publish*PublicationToGitHubPackagesRepository` tasks.

> Multi-OS desktop JVM release publishing (`publishJvmPublicationTo*` with `-PreleaseBuild=true`) compiles Linux and
> Windows native libraries in addition to macOS; run it in CI with prebuilt libraries via `cargo.prebuiltLibraries`.

## Check the API

The facade exports coroutines and the generated DTOs from `:tachibana-bindings`. Publish both modules
with the same version. The bindings artifact carries the native libraries and Android consumer rules.
Run `./gradlew checkKotlinAbi` for both modules. After an intentional API change, run
`./gradlew updateKotlinAbi` on macOS and review the Android, JVM and Apple dumps before committing.

## Cancellation and ownership

Close each resolution with `use`, including empty selections. If cancellation prevents delivery,
the bridge releases the result. Cancellation signals a running reader call or import and waits for
native cleanup. A blocked Android provider read can delay cancellation until the read returns.
If an import reaches publication before cancellation, call `catalog.list()` to refresh the UI.

## Usage

Add the dependency from `mavenLocal()` or GitHub Packages:

```kotlin
commonMain.dependencies {
    implementation("io.github.ilyankin:tachibana-kmp:2.0.0")
}
```

### Import a dictionary and look up words

```kotlin
import io.github.ilyankin.tachibana.ImportEvent
import io.github.ilyankin.tachibana.TachibanaCatalog
import io.github.ilyankin.tachibana.TachibanaEngine
import io.github.ilyankin.tachibana.TachibanaSudachi

// 1. Import a Yomitan ZIP archive (streams progress and supports coroutine cancellation).
TachibanaCatalog.open(storeDir).use { catalog ->
    catalog.importFileFlow(zipPath).collect { event ->
        when (event) {
            is ImportEvent.Progress -> println("${event.progress.phase}: ${event.progress.entries}")
            is ImportEvent.Completed -> println("Installed ${event.dictionary.title}")
        }
    }
}

// 2. Optional: attach an on-disk Sudachi system.dic (opened via read-only mmap, not copied to heap).
val sudachi = TachibanaSudachi.open(systemDicPath)

// 3. Open engine and pinned lookup session.
TachibanaEngine.open(storeDir, sudachi = sudachi).use { engine ->
    engine.session().use { session ->
        val text = "昨日、食べました。"
        val position = 3u // UTF-16 code units (default)

        // Lazy path: always close ResolutionHandle with `use` (even when words is empty).
        session.resolve(text, position).use { handle ->
            val loaded = handle.loadWords(handle.words.take(1))
            println(loaded.words.first().details.term) // 食べる
        }

        // Eager one-call path (retains no handle).
        val eager = session.lookupWords(text, position)
        println(eager.words.first().term)
    }
}
sudachi.close()
```

### Run a tap in one dispatch

Each suspend call switches to the session dispatcher and back. From `Dispatchers.Main`, wrap a series of calls in one
`withContext` on the dispatcher the engine was opened with (`Dispatchers.IO` by default). The inner calls then run
without switching threads; cancellation works the same way.

```kotlin
val loaded = withContext(Dispatchers.IO) {
    session.resolve(text, position).use { handle -> handle.loadWords(handle.words) }
}
```

On a Pixel 9 this saved about 1 ms per tap with an idle UI and about 3 ms while the UI redraws every frame
([measurements](../../experiments/ffi-benchmark/results.md#facade-handoff-cost-pixel-9-task-8)).

### Android Storage Access Framework (`Uri`) import

On Android, `androidMain` provides `importUri` and `importUriFlow` extensions on `TachibanaCatalog` that stage the
`content://` stream into `context.cacheDir` for seekable ZIP reading and remove the temporary file in `finally`:

```kotlin
catalog.importUriFlow(context, pickedUri).collect { event -> /* ... */ }
```

## Platform notes

- **Sudachi dictionary placement**: the Sudachi engine code is compiled into the native bridge (~1.9 MB per ABI), while
  `system.dic` (~115 MB for SudachiDict small) is never bundled. Store downloaded `system.dic` as an uncompressed file
  in `context.noBackupFilesDir` (Android) or `Application Support` / `Caches` with backup excluded (iOS) and open it
  with `TachibanaSudachi.open(path)`.
- **Android 16 KB page alignment & R8**: all Android `.so` libraries link with `-Wl,-z,max-page-size=16384`, and the
  AAR publishes `consumer-rules.pro` (`proguard.txt`) keeping JNA and `uniffi.*` classes.
- **iOS symbol isolation**: `IsolateIosStaticLibTask` repackages each iOS `staticlib` with
  `ld -r -exported_symbols_list` + `strip -x` and fails the build if any `_sqlite3_*` or `_ZSTD_*` symbol leaks out,
  preventing duplicate-symbol collisions with Room KMP, SQLDelight, or other native SQLite/zstd libraries.
