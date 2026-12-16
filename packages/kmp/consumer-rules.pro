# Consumer R8/ProGuard rules for io.github.ilyankin:tachibana-kmp.
# JNA binds native UniFFI C symbols via reflection; shrinking or renaming these classes breaks runtime loading.

-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.Library { *; }
-keep class * implements com.sun.jna.Callback { *; }
-keep class * extends com.sun.jna.Structure { *; }
-keepclassmembers class * extends com.sun.jna.Structure {
    public <fields>;
    public <init>(...);
}

-keep class uniffi.tachibana.** { *; }
-keep class uniffi.tachibana_ffi.** { *; }
-dontwarn java.awt.**
-dontwarn com.sun.jna.**
