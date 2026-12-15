#!/bin/bash
set -euo pipefail
unset RUSTUP_TOOLCHAIN
cd "$(dirname "$0")/../.."
: "${JNA_JAR:?Set JNA_JAR to the JNA 5.17.0 jar}"
printf '%s  %s\n' b3a9408e7c51e08ef0e3bfcc08f443f6ec0f6191ba8cd7c18d53d2b22e5bdbc0 "$JNA_JAR" | shasum -a 256 -c -
export CARGO_TARGET_DIR="$PWD/tests/bindings/target"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
lib="$CARGO_TARGET_DIR/debug"
(
  cd tests/bindings
  cargo build --locked --features bindgen --bin bindgen
  cargo build --locked --lib --bin sizes
  "$lib/bindgen" generate -l kotlin -l swift -n -o "$work" "$lib/libreader_smoke.dylib"
)
cargo build --locked -p tachibana-cli --target-dir target
python3 tests/bindings/fixture.py "$work/archive.zip"
target/debug/tachibana import "$work/archive.zip" "$work/store"
"$lib/sizes" "$work/store"
swiftc -module-cache-path "$work/cache" -Xcc "-fmodule-map-file=$work/tachibanaFFI.modulemap" \
  -Xcc "-fmodule-map-file=$work/reader_smokeFFI.modulemap" -L "$lib" -lreader_smoke \
  "$work"/*.swift tests/bindings/main.swift -o "$work/swift-smoke"
kotlinc "$work"/uniffi/*/*.kt tests/bindings/Smoke.kt -cp "$JNA_JAR" -include-runtime -d "$work/smoke.jar"
export DYLD_LIBRARY_PATH="$lib"
python3 tests/bindings/measure.py "$work/swift-smoke" "$work/store"
python3 tests/bindings/measure.py java -Djna.library.path="$lib" -cp "$work/smoke.jar:$JNA_JAR" SmokeKt "$work/store"
