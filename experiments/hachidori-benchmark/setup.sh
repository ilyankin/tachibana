#!/bin/sh
# Fetches Hachidori at the pinned commit and builds both engines, natively and for the browser.
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(CDPATH= cd -- "$here/../.." && pwd)
work=$here/work
hachidori=${HACHIDORI_DIR:-$work/hachidori}
commit=2e4b272df8c5
binaryen=${BINARYEN_VERSION:-132.0.0}
mkdir -p "$work"

if [ ! -d "$hachidori/.git" ]; then
    git clone https://github.com/bee-san/hachidori "$hachidori"
fi
git -C "$hachidori" checkout --quiet "$commit"
git -C "$hachidori" submodule update --init --recursive

# Native. Both sides are optimized release builds with link-time optimization, and neither uses -march=native.
(cd "$repo" && cargo build --release --locked -p tachibana-cli --example hachidori_perf)
cmake -S "$here/native" -B "$work/native" -DHACHIDORI_DIR="$hachidori" -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INTERPROCEDURAL_OPTIMIZATION=ON -DCMAKE_POLICY_DEFAULT_CMP0069=NEW
cmake --build "$work/native" --parallel 8 --target hoshidicts-perf

# Browser. Hachidori commits its WebAssembly build (extension/vendor); only tachibana is built here, the way the npm
# package is released: the wasm-release profile and wasm-opt -Oz.
npm install --prefix "$work/binaryen" --no-audit --no-fund "binaryen@$binaryen"
export PATH="$work/binaryen/node_modules/.bin:$PATH"
npm ci --prefix "$repo/packages/tachibana" --no-audit --no-fund
REQUIRE_WASM_OPT=1 npm --prefix "$repo/packages/tachibana" run build:wasm
"$repo/packages/tachibana/node_modules/.bin/playwright" install chromium

# A second, labelled build shows how much of the browser difference comes from the size-optimized release profile.
(cd "$repo" && CARGO_PROFILE_WASM_RELEASE_OPT_LEVEL=3 RUSTFLAGS="-C target-feature=+simd128" \
    CARGO_TARGET_DIR="$work/target-speed" scripts/cargo-wasm.sh build -p tachibana-wasm --profile wasm-release --locked)
wasm-bindgen --target web --out-dir "$work/wasm-speed" \
    "$work/target-speed/wasm32-unknown-unknown/wasm-release/tachibana_wasm.wasm"
wasm-opt -O3 --enable-simd --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals \
    -o "$work/wasm-speed/tachibana_wasm_bg.wasm" "$work/wasm-speed/tachibana_wasm_bg.wasm"
