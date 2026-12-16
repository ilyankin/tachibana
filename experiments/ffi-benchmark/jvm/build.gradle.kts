plugins {
    kotlin("jvm") apply false
    kotlin("multiplatform") apply false
}

// Root coordinates shared JDK 25 and native-library paths for isolated :jna and :ffm subprojects.
subprojects {
    group = "io.github.ilyankin.benchmark"
    version = "0.1.0"
}
