# Tachibana KMP (`io.github.ilyankin:tachibana-kmp`)

Use [Tachibana](../../README.md) in Android and iOS apps (`iosArm64`, `iosSimulatorArm64`).
The mobile Maven release excludes the desktop JVM target. JVM tests run locally on the host.
The bridge uses [UniFFI](../../crates/tachibana-ffi) `0.32.0` and [OxiKT](https://github.com/UbiqueInnovation/oxikt) `1.5.0`.

## Requirements

| Component | Version |
|---|---|
| Kotlin Multiplatform | `2.4.21` |
| Android Gradle Plugin | `9.3.1` (`com.android.kotlin.multiplatform.library`) |
| Android `compileSdk` / `minSdk` | `37` (required by `dev.oxikt:runtime-android:1.5.0`) / `24` |
| Gradle | `9.7.1` (included via `./gradlew`) |
| iOS deployment target | `15.0` |
| Rust toolchain | `1.100.0` (from root `rust-toolchain.toml`) |

## Build and test locally

Run these commands in `packages/kmp/` on macOS with Xcode, Android SDK 37 and NDK 29.0.14206865.
Set `ANDROID_HOME` to the SDK directory. Run `adb devices` and check that the test device is online.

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

## Publish to Maven Central

The maintainer runs **Publish KMP to Maven Central** on `main` to sign the tested mobile repository and upload it through the Central Portal Publisher API.

Before starting, verify ownership of `io.github.ilyankin` in the [Central Portal](https://central.sonatype.com/) and publish the [GPG public key](https://central.sonatype.org/publish/requirements/gpg/).
Configure the GitHub environment `maven-central` with a required reviewer, the Actions variable `SIGNING_FINGERPRINT` (full public fingerprint), and these secrets:
- `SIGNING_KEY` (ASCII-armored private key) and `SIGNING_PASSWORD` (passphrase)
- `CENTRAL_USERNAME` and `CENTRAL_PASSWORD` (generated under Central Portal **Account → Generate User Token**)

1. Set `VERSION_NAME` in [gradle.properties](gradle.properties). Run the
   [consumer checks](../kmp-consumer-test/README.md) on macOS. Both frameworks must link and the Android smoke test
   must pass. Keep the original Cargo binaries private for crash reports.
2. Run **Publish KMP to Maven Central** on `main` with that version and `publishing_type` (`USER_MANAGED` by default, or `AUTOMATIC`). A mismatched version fails before signing.
   Approve the `publish` job after checking the commit and the consumer results. The job verifies every signature, uploads the bundle to Central Portal, and waits for validation.
3. With `USER_MANAGED`, open [Central Portal Deployments](https://central.sonatype.com/publishing/deployments), review both modules and their mobile variants once `VALIDATED`, and click **Publish**.
   Drop a failed deployment, fix the reported file, and rerun the workflow. Published versions are immutable. If upload fails after signing, the signed ZIP is saved as a fallback workflow artifact (`central-<version>`) for 3 days.

To check the bundle locally, select a signing key by exporting `SIGNING_FINGERPRINT` and unlock it with your GPG agent.
Run `python3 ../kmp-consumer-test/verify-repo.py --bundle` after the consumer checks. Look for
`Verified` and the ZIP path in `build/`. A checksum mismatch means the repository must be rebuilt before signing.

## Check the API

The facade exports coroutines and the generated DTOs from `:tachibana-bindings`. Publish both modules
with the same version. The bindings artifact carries the native libraries and Android consumer rules.
Run `./gradlew checkKotlinAbi` for both modules. After an intentional API change, run
`./gradlew updateKotlinAbi` on macOS and review the Android, JVM and Apple dumps before committing.

## Usage

Use `google()` and `mavenCentral()` after publication. For local builds add `mavenLocal()` first.
The same dependency also works with the authenticated GitHub Packages repository.

```kotlin
commonMain.dependencies {
    implementation("io.github.ilyankin:tachibana-kmp:2.1.0")
}
```

In the Android app module, limit native packaging to the ABIs shared by Tachibana, OxiKT and JNA.
JNA also supplies libraries for architectures without a Tachibana binary.

```kotlin
android {
    defaultConfig {
        ndk.abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64")
    }
}
```

### Open once and reuse the client

On Android, open one client per installation from a suspend function. Keep it in the application or
profile scope. Call `client.close()` when its owner shuts down.

```kotlin
import io.github.ilyankin.tachibana.Tachibana
import io.github.ilyankin.tachibana.importUri
import io.github.ilyankin.tachibana.open

val client = Tachibana.open(context)

// Run once when the user selects a dictionary.
client.dictionaries.importUri(context, pickedUri)

// Reuse the same client for subsequent taps.
val text = "昨日、食べました。"
val position = text.indexOf('食')
val first = client.withResolution(text, position) { it.loadFirst() }
println(first?.term) // 食べる
```

Android stores the catalog and dictionaries under `context.noBackupFilesDir/tachibana`.
They persist across launches and are excluded from [Auto Backup](https://developer.android.com/identity/data/autobackup).
To use an existing installation or a custom backup policy, pass its directory explicitly.
In common code, use `Tachibana.open(directory = storeDir)` and `client.dictionaries.importFile(zipPath)`.
Reopen the same directory on the next launch and skip the import.

### Read a consistent dictionary version

`client.lookupWords(text, position, ResolveOptions(maxWords = 5))` loads the selected articles in one
native call. Use `withResolution` for lazy loading. To read resources from the same snapshots as a lookup,
keep both operations inside `withReader`.

```kotlin
client.withReader { reader ->
    val result = reader.lookupWords(text, position)
    val styles = reader.dictionaries.map { reader.loadResource(it.snapshotId, "styles.css").bytes }
    // Render the result using styles from these snapshots.
}
```

Keep the returned data. Readers and resolutions are valid only within their blocks. The first read opens
a session. Changes through `client.dictionaries` take effect on the next read. Existing blocks finish on
their original snapshots. Call `client.refresh()` after changes made through another client or catalog.
Closing the client rejects new operations with `IllegalStateException` and lets active reads finish.

### Observe installed dictionaries

Collect `client.dictionaries.observe()` to get the current list and subsequent distinct states.
Updates can coalesce. Observation finishes when the client closes. Each collection of an import flow
starts a new import. Set `progressInterval = 100.milliseconds` to change the polling interval
(default 50 ms, positive finite Kotlin `Duration`).

Cancellation signals the active native operation and waits for cleanup. If an import committed before
cancellation, the next read picks up the change. Check `client.dictionaries.list()` before retrying.
Android signals providers during open. A blocked stream read can delay cancellation until it returns.

### Control session lifetime explicitly

For a long-lived pinned session, use `TachibanaEngine` directly. A standalone `TachibanaCatalog`
manages imports. Open a new session to see changes. Close every manually acquired handle with `use`,
even if its selection is empty. The caller owns any supplied Sudachi analyzer.

```kotlin
TachibanaSudachi.open(systemDicPath).use { sudachi ->
    TachibanaEngine.open(storeDir, sudachi = sudachi).use { engine ->
        engine.withSession { session ->
            val first = session.withResolution(text, position) { it.loadFirst() }
            println(first?.term)
        }
    }
}
```

Pass a non-negative Kotlin string index (`Int`) for UTF-16, or specify `unit = CoordinateUnit.UTF8_BYTES`
for byte offsets. Check for `-1` after `indexOf`. Negative positions and nonpositive limits throw
`IllegalArgumentException`. Rust validates character boundaries and reports invalid offsets via `TachibanaException`.

Inside `withResolution`, inspect `decision` and `words` before loading articles. Call `load(word)` for one
`WordDetails`, or `loadWords(subset)` and `loadAll()` for a list of `LoadedWord` in display order.
Use words from the same resolution. Its handle manages release.

### Run a tap in one dispatch

Each suspend call switches to the session dispatcher and back. From `Dispatchers.Main`, wrap a series of calls in one
`withContext` on the dispatcher the engine was opened with (`Dispatchers.IO` by default). The inner calls then run
without switching threads; cancellation works the same way.

```kotlin
val loaded = withContext(Dispatchers.IO) {
    session.withResolution(text, position) { it.loadAll() }
}
```

On a Pixel 9 this saved about 1 ms per tap with an idle UI and about 3 ms while the UI redraws every frame
([measurements](../../experiments/ffi-benchmark/results.md#facade-handoff-cost-pixel-9-task-8)).

### Android Storage Access Framework (`Uri`) import

On Android, `androidMain` provides `importUri` and `importUriFlow` extensions on `DictionaryOperations` that stage the
`content://` stream into `context.cacheDir` for seekable ZIP reading and remove the temporary file in `finally`.
Subsequent imports retry cleanup of unlocked staging files older than a day.

```kotlin
client.dictionaries.importUriFlow(context, pickedUri).collect { event -> /* ... */ }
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
