# Keep rules for PanamaPort + uniffi-bindgen-java Android FFM bindings under R8 minification.
-keep class com.v7878.** { *; }
-keep class uniffi.tachibana.** { *; }
-keep class uniffi.tachibana_ffi.** { *; }
-keep class io.github.ilyankin.bench.panama.** { *; }
-dontwarn com.v7878.**
-dontwarn sun.misc.Unsafe
-dontwarn dalvik.system.**
