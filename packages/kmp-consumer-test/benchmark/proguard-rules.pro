# Keep the public SDK facade for androidTest callers when R8 minifies the benchmark library module.
-keep class io.github.ilyankin.tachibana.** { *; }
