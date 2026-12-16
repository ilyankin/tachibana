# Instrumentation calls this single entry point. SDK rules must come from the published AAR.
-keep class io.github.ilyankin.consumer.BridgeSmoke { public *; }
# AndroidJUnitRunner lives in a separate APK but uses the app's copy of the Kotlin standard library.
-keep class kotlin.** { *; }
