package io.github.ilyankin.bench;

import java.util.concurrent.TimeUnit;
import org.openjdk.jmh.annotations.*;

@BenchmarkMode(Mode.AverageTime)
@OutputTimeUnit(TimeUnit.MICROSECONDS)
@State(Scope.Thread)
public class ManagedReaderBenchmark {
    private TransportOps ops;

    @Setup
    public void open() {
        ops = new TransportOps(System.getProperty("tachibana.bench.sudachi"));
        int words = ops.kotlinTapEndToEnd();
        if (words == 0 || ops.managedTap() != words) {
            throw new IllegalStateException("Different tap results");
        }
    }

    @Benchmark
    public int direct() {
        return ops.kotlinTapEndToEnd();
    }

    @Benchmark
    public int managed() {
        return ops.managedTap();
    }

    @TearDown
    public void close() {
        ops.close();
    }
}
