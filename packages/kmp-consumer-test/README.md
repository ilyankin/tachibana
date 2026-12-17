# Check the packaged Android reader

Run these commands from the repository root on macOS with both Apple targets and the
Android NDK installed. The first build writes the two KMP modules to a local test repository.
The consumer builds resolve them by Maven coordinates. The iOS check links both release frameworks and calls
the packaged native library on the simulator. The Android build runs separately and needs only the Android toolchain.

```sh
packages/kmp/gradlew -p packages/kmp -PmobileOnly=true -PreleaseBuild=true \
  publishKotlinMultiplatformPublicationToBridgeTestRepository \
  publishAndroidPublicationToBridgeTestRepository \
  publishIosArm64PublicationToBridgeTestRepository \
  publishIosSimulatorArm64PublicationToBridgeTestRepository
python3 packages/kmp-consumer-test/verify-repo.py
packages/kmp/gradlew -p packages/kmp-consumer-test -PiosConsumer \
  :ios:iosSimulatorArm64Test :ios:linkReleaseFrameworkIosArm64 :ios:linkReleaseFrameworkIosSimulatorArm64
packages/kmp/gradlew -p packages/kmp-consumer-test :app:assembleDebug :app:assembleRelease :app:connectedReleaseAndroidTest
packages/kmp-consumer-test/verify-apk.sh packages/kmp-consumer-test/app/build/outputs/apk/release/app-release.apk
```

Use an emulator or a dedicated test device. Release builds here use debug signing for instrumentation.
To test Sudachi, pass `-PsmokeAssets=/absolute/directory` containing only a licensed `system.dic`.
Keep this directory and the resulting instrumentation APK private. For the Hotaru configuration,
use Gradle 9.9.3 with `-PagpVersion=9.5.3 -PkotlinVersion=2.5.0`.

The smoke app keeps its entry point and Kotlin standard library for AndroidJUnitRunner.
Tachibana, OxiKT and JNA rely on the rules shipped in their artifacts. Limit the app to
arm64-v8a, armeabi-v7a and x86_64. JNA alone ships additional architectures.
The APK check verifies ZIP alignment and every 64-bit ELF load segment. Run the installed
application on a 16 KB image to test actual loading.

## Map the existing Hotaru engine before migration

Hotaru's engine and the SDK both generate `uniffi.tachibana`. Give the SDK sole ownership
of these records before adding it to the app. Compare the following behavior at that boundary.

| Existing engine | Destination |
|---|---|
| open, open_for_reader, analyzer_error | TachibanaEngine.open and TachibanaSudachi.open. Preserve Hotaru's analyzer fallback in its adapter. |
| import_zip, replace_zip, progress and cancellation | TachibanaCatalog.importFile or importUri with replaceDictionaryId and coroutine cancellation |
| list, order, enable, rename and delete | TachibanaCatalog |
| lookup_reader and lookup_reader_cards | TachibanaSession.resolve with loadWords, or lookupWords. Verify card grouping and highlights. |
| lookup_exact, lookup_japanese_at and analyze_text | lookupExact, lookupJapaneseAt and analyzeText |
| article, articles, resource, tags, metadata and term_meta_batch | loadArticle, loadArticles, loadResource, tags, metadata and termMeta |
| EPUB, ッツ, archive access, OCR, file checksums and Sudachi installation | Retain application-specific Rust functions in Hotaru. Remove their dependence on duplicated contract bindings before switching. |
