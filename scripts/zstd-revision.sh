#!/bin/sh
# Checks the path dependency against the revision recorded in Cargo.toml, including its pinned C submodule.
set -eu

if [ "${1:---check}" != --check ] || [ "$#" -gt 1 ]; then
    echo "usage: $0 [--check]" >&2
    exit 2
fi

crate=$(cd "$(dirname "$0")/.." && pwd)
checkout=$crate/../06-import-compression/zstd-rs
revision=$(sed -n 's/^revision = "\([0-9a-f]*\)"$/\1/p' "$crate/Cargo.toml")
if [ "${#revision}" -ne 40 ]; then
    echo "missing zstd-rs revision in Cargo.toml" >&2
    exit 1
fi
head=$(git -C "$checkout" rev-parse HEAD)
if [ "$head" != "$revision" ]; then
    echo "zstd-rs is at $head, expected $revision" >&2
    exit 1
fi
if [ -n "$(git -C "$checkout" status --porcelain --untracked-files=all)" ]; then
    echo "zstd-rs has local changes" >&2
    exit 1
fi
submodules=$(git -C "$checkout" submodule status --recursive)
mismatched=$(printf '%s\n' "$submodules" | sed -n '/^[+U-]/p')
if [ -n "$mismatched" ]; then
    echo "zstd-rs has an uninitialized, mismatched or conflicted submodule" >&2
    exit 1
fi
echo "zstd-rs: $revision (clean, submodules match)"
