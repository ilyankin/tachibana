package io.github.ilyankin.bench;

import java.util.concurrent.TimeUnit;
import org.openjdk.jmh.annotations.Benchmark;
import org.openjdk.jmh.annotations.BenchmarkMode;
import org.openjdk.jmh.annotations.Fork;
import org.openjdk.jmh.annotations.Level;
import org.openjdk.jmh.annotations.Measurement;
import org.openjdk.jmh.annotations.Mode;
import org.openjdk.jmh.annotations.OutputTimeUnit;
import org.openjdk.jmh.annotations.Scope;
import org.openjdk.jmh.annotations.Setup;
import org.openjdk.jmh.annotations.State;
import org.openjdk.jmh.annotations.TearDown;
import org.openjdk.jmh.annotations.Warmup;
import org.openjdk.jmh.infra.Blackhole;

/**
 * Shared JMH microbenchmark compiled independently into both `:jna` (OxiKT 1.5.0 / JNA) and
 * `:ffm` (uniffi-bindgen-java 0.5.2 / JDK 25 FFM) so both transports execute identical benchmark
 * code in separate JVM processes against the same hashed native binaries.
 */
@BenchmarkMode(Mode.AverageTime)
@OutputTimeUnit(TimeUnit.NANOSECONDS)
@Warmup(iterations = 3, time = 1, timeUnit = TimeUnit.SECONDS)
@Measurement(iterations = 5, time = 1, timeUnit = TimeUnit.SECONDS)
@Fork(value = 1, jvmArgsAppend = {"--enable-native-access=ALL-UNNAMED"})
@State(Scope.Thread)
public class BridgeBenchmark {
    private TransportOps ops;

    @Setup(Level.Trial)
    public void setUp() {
        String sudachi = System.getProperty("tachibana.bench.sudachi");
        ops = new TransportOps(sudachi);
    }

    @TearDown(Level.Trial)
    public void tearDown() {
        if (ops != null) {
            ops.close();
        }
    }

    // --- Synthetic boundary calls (same libffi_bench_fixture.dylib) ---

    @Benchmark
    public void synthNoop() {
        ops.noop();
    }

    @Benchmark
    public long synthAddI64() {
        return ops.addI64();
    }

    @Benchmark
    public void synthEchoString16(Blackhole bh) {
        bh.consume(ops.echoString16());
    }

    @Benchmark
    public void synthEchoString256(Blackhole bh) {
        bh.consume(ops.echoString256());
    }

    @Benchmark
    public void synthEchoString4096(Blackhole bh) {
        bh.consume(ops.echoString4096());
    }

    @Benchmark
    public long synthChecksumString256() {
        return ops.checksumString256();
    }

    @Benchmark
    public void synthPrebuiltString256(Blackhole bh) {
        bh.consume(ops.prebuiltString256());
    }

    @Benchmark
    public void synthEchoBytes1K(Blackhole bh) {
        bh.consume(ops.echoBytes1K());
    }

    @Benchmark
    public void synthEchoBytes64K(Blackhole bh) {
        bh.consume(ops.echoBytes64K());
    }

    @Benchmark
    public void synthEchoRecords1(Blackhole bh) {
        bh.consume(ops.echoRecords1());
    }

    @Benchmark
    public void synthEchoRecords1000(Blackhole bh) {
        bh.consume(ops.echoRecords1000());
    }

    @Benchmark
    public long synthHandleLifecycle() {
        return ops.handleLifecycle();
    }

    // --- Matched generated reader calls (same libtachibana_ffi.dylib) ---

    @Benchmark
    public int readerGenResolveAndRelease() {
        return ops.genResolveAndRelease();
    }

    @Benchmark
    public int readerGenLoadSelected() {
        return ops.genLoadSelected();
    }

    @Benchmark
    public int readerGenLookupWords() {
        return ops.genLookupWords();
    }

    @Benchmark
    public int readerGenLookupJapaneseAt() {
        return ops.genLookupJapaneseAt();
    }

    @Benchmark
    public int readerGenAnalyzeText() {
        return ops.genAnalyzeText();
    }

    @Benchmark
    public int readerGenTermMeta() {
        return ops.genTermMeta();
    }

    @Benchmark
    public int readerGenLoadResource() {
        return ops.genLoadResource();
    }

    // --- Equivalent Kotlin suspend wrapper end-to-end tap (resolve + loadWords + release) ---

    @Benchmark
    public int readerKotlinTapEndToEnd() {
        return ops.kotlinTapEndToEnd();
    }
}
