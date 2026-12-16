#!/usr/bin/env python3
"""Prepare the disposable UniFFI 0.33.0 engine copy inside experiments/ffi-benchmark/mozilla-033/build/engine-src.

Modes:
- default: applies only `uniffi-033.patch` (manifest + uniffi.toml pin to 0.33.0). Used by `android-jna-033`.
- `--strip-non-exhaustive`: additionally removes `#[non_exhaustive]` attributes inside the disposable copy to work
  around the upstream `uniffi-bindgen-kotlin-jni 0.33.0` E0639 bug on external `#[non_exhaustive]` structs
  (reproduced in `repro-non-exhaustive/`). Used by `android-jni-033`.
"""
from __future__ import annotations

import hashlib
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent.parent
DST = HERE / "build/engine-src"
PATCH = HERE / "uniffi-033.patch"
STAMP = HERE / "build/engine-src.stamp"

COPY_FILES = [
    "Cargo.toml",
    "build.rs",
    "uniffi.toml",
]
COPY_DIRS = [
    "src",
    "crates/tachibana-ffi",
    "crates/tachibana-sudachi",
    "third_party/kanji-variants",
    "third_party/sudachi-rs",
]


def compute_input_digest(strip_non_exhaustive: bool) -> str:
    h = hashlib.sha256()
    h.update(f"strip_non_exhaustive={strip_non_exhaustive}\0".encode())
    if PATCH.is_file():
        h.update(b"PATCH\0")
        h.update(PATCH.read_bytes())
    for rel in COPY_FILES:
        p = ROOT / rel
        h.update(rel.encode() + b"\0")
        h.update(p.read_bytes())
    for rel_dir in COPY_DIRS:
        base = ROOT / rel_dir
        for path in sorted(base.rglob("*")):
            if path.is_file() and "target" not in path.parts:
                h.update(str(path.relative_to(ROOT)).encode() + b"\0")
                h.update(path.read_bytes())
    return h.hexdigest()


def copy_engine() -> None:
    if DST.exists():
        shutil.rmtree(DST)
    DST.mkdir(parents=True, exist_ok=True)
    for rel in COPY_FILES:
        src = ROOT / rel
        dst = DST / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)
    for rel_dir in COPY_DIRS:
        shutil.copytree(
            ROOT / rel_dir,
            DST / rel_dir,
            ignore=shutil.ignore_patterns("target", ".git"),
        )


def prepare(*, strip_non_exhaustive: bool = False, force: bool = False) -> str:
    if not PATCH.is_file():
        raise SystemExit(f"Missing retained patch: {PATCH}")
    digest = compute_input_digest(strip_non_exhaustive)
    if not force and DST.is_dir() and STAMP.is_file() and STAMP.read_text().strip() == digest:
        return digest

    copy_engine()
    res = subprocess.run(
        ["patch", "-p1", "--batch", "--forward", "-i", str(PATCH)],
        cwd=DST,
        text=True,
        capture_output=True,
        check=False,
    )
    if res.returncode != 0:
        sys.stderr.write(res.stdout)
        sys.stderr.write(res.stderr)
        raise SystemExit(f"Failed to apply {PATCH} cleanly (exit {res.returncode})")

    if strip_non_exhaustive:
        for rs in sorted((DST / "src").rglob("*.rs")):
            text = rs.read_text()
            if "#[non_exhaustive]\n" in text:
                rs.write_text(text.replace("#[non_exhaustive]\n", ""))

    STAMP.write_text(digest + "\n")
    return digest


if __name__ == "__main__":
    force = "--force" in sys.argv[1:]
    strip_ne = "--strip-non-exhaustive" in sys.argv[1:]
    digest = prepare(strip_non_exhaustive=strip_ne, force=force)
    mode = "strip-non-exhaustive" if strip_ne else "clean-033"
    print(f"Prepared {DST.relative_to(ROOT)} ({mode}, digest={digest[:12]})")
