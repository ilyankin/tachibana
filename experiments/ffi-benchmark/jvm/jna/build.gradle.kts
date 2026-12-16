plugins {
    kotlin("jvm")
}

val repoRoot = rootProject.projectDir.parentFile.parentFile.parentFile
val tachibanaDylib = File(repoRoot, "target/release/libtachibana_ffi.dylib").absolutePath
val fixtureDylib = File(repoRoot, "experiments/ffi-benchmark/rust-fixture/target/release/libffi_bench_fixture.dylib").absolutePath

java {
    toolchain {
        languageVersion.set(JavaLanguageVersion.of(25))
    }
}

sourceSets {
    main {
        kotlin.srcDir(File(repoRoot, "experiments/ffi-benchmark/shared"))
        java.srcDir(rootProject.file("src/jmh/java"))
    }
}

dependencies {
    implementation(project(":jna-fixture"))
    implementation(files(File(repoRoot, "packages/kmp/build/libs/tachibana-kmp-jvm-2.0.0.jar")))
    implementation(files(File(repoRoot, "packages/kmp/tachibana-bindings/build/libs/tachibana-bindings-jvm-2.0.0.jar")))
    implementation("dev.oxikt:runtime-jvm:1.5.0")
    implementation("net.java.dev.jna:jna:5.19.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.11.0")
    implementation("org.openjdk.jmh:jmh-core:1.37")
    annotationProcessor("org.openjdk.jmh:jmh-generator-annprocess:1.37")
}

fun JavaExec.configureNativeProps() {
    jvmArgs(
        "--enable-native-access=ALL-UNNAMED",
        "-Duniffi.component.tachibana.libraryOverride=$tachibanaDylib",
        "-Duniffi.component.tachibana_ffi.libraryOverride=$tachibanaDylib",
        "-Duniffi.component.ffi_bench_fixture.libraryOverride=$fixtureDylib",
    )
    providers.gradleProperty("sudachiPath").orNull?.let { path ->
        jvmArgs("-Dtachibana.bench.sudachi=$path")
    }
}

tasks.register<JavaExec>("verifyJna") {
    dependsOn(tasks.named("classes"))
    classpath = sourceSets.main.get().runtimeClasspath
    mainClass.set("io.github.ilyankin.bench.JnaMainKt")
    configureNativeProps()
    val cliArgs = mutableListOf("--verify")
    if (providers.gradleProperty("tamperSpan").orNull == "true") cliArgs.add("--tamper-span")
    providers.gradleProperty("payloadOutput").orNull?.let {
        cliArgs.add("--payload-output")
        cliArgs.add(it)
    }
    args = cliArgs
}

tasks.register<JavaExec>("runJmh") {
    dependsOn(tasks.named("classes"))
    classpath = sourceSets.main.get().runtimeClasspath
    mainClass.set("org.openjdk.jmh.Main")
    configureNativeProps()
    val output = providers.gradleProperty("jmhOutput").getOrElse(
        layout.buildDirectory.file("jmh-jna.json").get().asFile.absolutePath,
    )
    val filter = providers.gradleProperty("jmhFilter").getOrElse("BridgeBenchmark")
    val forks = providers.gradleProperty("jmhForks").getOrElse("1")
    val warmup = providers.gradleProperty("jmhWarmup").getOrElse("3")
    val iters = providers.gradleProperty("jmhIters").getOrElse("5")
    val time = providers.gradleProperty("jmhTime").getOrElse("1s")
    val extraJvmArgs = buildList {
        add("--enable-native-access=ALL-UNNAMED")
        add("-Duniffi.component.tachibana.libraryOverride=$tachibanaDylib")
        add("-Duniffi.component.tachibana_ffi.libraryOverride=$tachibanaDylib")
        add("-Duniffi.component.ffi_bench_fixture.libraryOverride=$fixtureDylib")
        providers.gradleProperty("sudachiPath").orNull?.let { add("-Dtachibana.bench.sudachi=$it") }
    }
    args = listOf(
        filter,
        "-f", forks,
        "-wi", warmup,
        "-w", time,
        "-i", iters,
        "-r", time,
        "-prof", "gc",
        "-rf", "json",
        "-rff", output,
        "-jvmArgsAppend", extraJvmArgs.joinToString(" "),
    )
}
