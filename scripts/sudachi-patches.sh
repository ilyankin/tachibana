#!/bin/sh
# Applies third_party/sudachi-rs/*.patch, in name order, to the sudachi.rs checkout the crate depends on by path
# (../02-language/sudachi-rs). Without them sudachi does not build for Android and wasm32. A patch already in the
# checkout is skipped, so the script can run before every build. With --check it changes nothing and exits 1 when a
# patch is missing or does not apply.
#
#   scripts/sudachi-patches.sh
#   scripts/sudachi-patches.sh --check
set -eu

crate=$(cd "$(dirname "$0")/.." && pwd)
checkout=${SUDACHI_RS:-$crate/../02-language/sudachi-rs}
base=1c21940
check=false
[ "${1:-}" = --check ] && check=true

head=$(git -C "$checkout" rev-parse --short=7 HEAD)
if [ "$head" != "$base" ]; then
    echo "sudachi-rs is at $head, the patches are made for $base" >&2
    exit 1
fi

status=0
applied=0
for patch in "$crate"/third_party/sudachi-rs/*.patch; do
    name=$(basename "$patch")
    if git -C "$checkout" apply --reverse --check "$patch" 2>/dev/null; then
        echo "$name: applied"
        applied=$((applied + 1))
    elif [ $applied = 0 ] && ! git -C "$checkout" diff --quiet; then
        # A patch can apply over another local change and break the build with it, as the old one-line Android fix did.
        echo "$name: missing, and the checkout has other changes; see git -C $checkout diff" >&2
        exit 1
    elif git -C "$checkout" apply --check "$patch" 2>/dev/null; then
        if $check; then
            echo "$name: missing"
            status=1
        else
            git -C "$checkout" apply "$patch"
            echo "$name: applied now"
            applied=$((applied + 1))
        fi
    else
        echo "$name: does not apply; compare git -C $checkout diff with the patch" >&2
        exit 1
    fi
done
exit $status
