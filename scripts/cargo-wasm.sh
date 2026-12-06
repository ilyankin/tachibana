#!/bin/sh
# Runs cargo for wasm32-unknown-unknown with no default features; tests enable import, builds read installations.
# Supplies what sqlite-wasm-rs needs to compile SQLite: clang with the WebAssembly target and an archiver that keeps wasm objects. The ar of macOS writes
# an empty libwsqlite3.a, and the link then misses every sqlite3_* symbol; llvm-ar comes from the rustup component
# llvm-tools. Tests run under node through wasm-bindgen-test-runner of wasm-bindgen-cli, the version of Cargo.lock.
#
#   scripts/cargo-wasm.sh test --test wasm
#   scripts/cargo-wasm.sh build --release --lib
set -eu

if [ "$#" -lt 1 ]; then
    echo "usage: $0 <cargo-subcommand> [args...]" >&2
    exit 2
fi

crate=$(cd "$(dirname "$0")/.." && pwd)
sysroot=$(rustc --print sysroot)
host=$(rustc -vV | sed -n 's/^host: //p')
if [ ! -d "$sysroot/lib/rustlib/wasm32-unknown-unknown" ]; then
    echo "wasm32-unknown-unknown target is missing; run: rustup target add wasm32-unknown-unknown" >&2
    exit 1
fi
ar=${AR_wasm32_unknown_unknown:-$sysroot/lib/rustlib/$host/bin/llvm-ar}
if [ ! -x "$ar" ]; then
    echo "no llvm-ar at $ar; run: rustup component add llvm-tools" >&2
    exit 1
fi
version=$(sed -n '/^name = "wasm-bindgen"$/{n;s/^version = "\(.*\)"$/\1/p;}' "$crate/Cargo.lock")
if [ "$1" = test ] && [ "$(wasm-bindgen-test-runner --version 2>/dev/null | cut -d' ' -f2)" != "$version" ]; then
    echo "wasm-bindgen-test-runner $version is missing; run: cargo install wasm-bindgen-cli --version $version --locked" >&2
    exit 1
fi

export AR_wasm32_unknown_unknown="$ar"
export CC_wasm32_unknown_unknown="${CC_wasm32_unknown_unknown:-clang}"
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner
command=$1
shift
if [ "$command" = test ]; then
    has_pkg=0
    for arg in "$@"; do
        case "$arg" in
            -p|--package|--package=*) has_pkg=1; break ;;
        esac
    done
    if [ "$has_pkg" -eq 0 ]; then
        set -- --features import "$@"
    fi
fi
exec cargo "$command" --manifest-path "$crate/Cargo.toml" --target wasm32-unknown-unknown --no-default-features "$@"
