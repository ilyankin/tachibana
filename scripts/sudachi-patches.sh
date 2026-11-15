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
base=1c21940d1ca6b045eb211ecc1cdb767326f3783f
check=false
case "${1:-}" in
    '') ;;
    --check) check=true ;;
    *) echo "usage: $0 [--check]" >&2; exit 2 ;;
esac
[ "$#" -le 1 ] || { echo "usage: $0 [--check]" >&2; exit 2; }

head=$(git -C "$checkout" rev-parse HEAD)
if [ "$head" != "$base" ]; then
    echo "sudachi-rs is at $head, the patches are made for $base" >&2
    exit 1
fi

# Reconstruct the allowed index and worktree in temporary storage. Neither the checkout's index nor its
# object database is written during validation, including --check failures.
temporary=$(mktemp -d)
trap 'rm -rf "$temporary"' EXIT HUP INT TERM
mkdir "$temporary/objects"
objects=$(git -C "$checkout" rev-parse --absolute-git-dir)/objects
expected_git() {
    GIT_INDEX_FILE="$temporary/index" GIT_OBJECT_DIRECTORY="$temporary/objects" \
        GIT_ALTERNATE_OBJECT_DIRECTORIES="$objects" git -C "$checkout" "$@"
}
expected_git read-tree HEAD
for patch in "$crate"/third_party/sudachi-rs/*.patch; do
    if git -C "$checkout" apply --cached --reverse --check "$patch" 2>/dev/null; then
        expected_git apply --cached "$patch"
    fi
done
expected_git ls-files --stage > "$temporary/expected"
git -C "$checkout" ls-files --stage > "$temporary/actual"
if ! cmp -s "$temporary/expected" "$temporary/actual"; then
    echo "sudachi-rs index has changes other than the expected patches" >&2
    exit 1
fi
git -C "$checkout" ls-files --others --exclude-standard --exclude=.DS_Store > "$temporary/untracked"
if [ -s "$temporary/untracked" ]; then
    echo "sudachi-rs has unexpected untracked files:" >&2
    cat "$temporary/untracked" >&2
    exit 1
fi

expected_git read-tree HEAD
: > "$temporary/missing"
for patch in "$crate"/third_party/sudachi-rs/*.patch; do
    name=$(basename "$patch")
    if git -C "$checkout" apply --reverse --check "$patch" 2>/dev/null; then
        echo "$name: applied"
        expected_git apply --cached "$patch"
    elif git -C "$checkout" apply --check "$patch" 2>/dev/null; then
        echo "$name: missing"
        printf '%s\n' "$patch" >> "$temporary/missing"
    else
        echo "$name: does not apply; compare git -C $checkout diff with the patch" >&2
        exit 1
    fi
done
if ! expected_git diff --quiet --; then
    echo "sudachi-rs worktree has changes other than the expected patches" >&2
    exit 1
fi
if [ -s "$temporary/missing" ]; then
    $check && exit 1
    while IFS= read -r patch; do
        git -C "$checkout" apply "$patch"
        echo "$(basename "$patch"): applied now"
    done < "$temporary/missing"
fi
