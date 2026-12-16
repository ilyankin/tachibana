# Keep rules for Mozilla UniFFI 0.33 Kotlin/JNI bindings under R8 minification.
# Rust JNI scaffolding resolves classes, constructors, and methods by JNI signature at runtime.
-keep class io.github.ilyankin.tachibana.** { *; }
-keep class uniffi.** { *; }
-keep class uniffi.tachibana.** { *; }
-keep class uniffi.tachibana_ffi.** { *; }
