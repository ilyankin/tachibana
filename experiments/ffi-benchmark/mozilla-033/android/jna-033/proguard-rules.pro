# Keep rules for stock Mozilla UniFFI 0.33 Kotlin/JNA bindings under R8 minification.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.Library { *; }
-keep class * implements com.sun.jna.Callback { *; }
-keep class * extends com.sun.jna.Structure { *; }
-keepclassmembers class * extends com.sun.jna.Structure {
    public <fields>;
    public <init>(...);
}
-keep class io.github.ilyankin.tachibana.** { *; }
-keep class uniffi.tachibana.** { *; }
-keep class uniffi.tachibana_ffi.** { *; }
-dontwarn java.awt.**
-dontwarn com.sun.jna.**
