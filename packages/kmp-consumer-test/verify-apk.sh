#!/usr/bin/env bash
set -euo pipefail
apk=${1:?Pass the minified release APK}
sdk=${ANDROID_HOME:?Set ANDROID_HOME}
ndk=${ANDROID_NDK_HOME:-"$sdk/ndk/29.0.14206865"}
readelf=$(find "$ndk/toolchains/llvm/prebuilt" -name llvm-readelf -print -quit)
"$sdk/build-tools/${BUILD_TOOLS_VERSION:-36.0.0}/zipalign" -c -P 16 4 "$apk"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
unzip -q "$apk" 'lib/*/*.so' -d "$tmp"
for abi in arm64-v8a x86_64 armeabi-v7a; do
    for name in tachibana_ffi oxikt_runtime jnidispatch; do
        test -s "$tmp/lib/$abi/lib$name.so" || { echo "Missing $name for $abi"; exit 1; }
    done
done
for lib in "$tmp"/lib/{arm64-v8a,x86_64}/*.so; do
    echo "${lib#"$tmp"/}"
    "$readelf" -lW "$lib" | awk '/^ *LOAD / { print $NF }' > "$tmp/alignment"
    test -s "$tmp/alignment"
    while read -r alignment; do
        ((alignment >= 16384)) || { echo "LOAD alignment $alignment"; exit 1; }
    done < "$tmp/alignment"
done
