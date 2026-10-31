#!/usr/bin/env python3
"""Measure the isolated FST prototype against an SDK-exported JPFI fixture."""

import argparse
import hashlib
import json
import platform
import subprocess
import tempfile
from pathlib import Path


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument("--frequency-zip", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--binary", type=Path, default=Path("scripts/frequency-fst/target/release/jpdict-frequency-fst-probe"))
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="jpdict-fst-") as temporary:
        compiled = Path(temporary) / "index.fst"
        invocation = [str(args.binary.resolve()), str(args.input.resolve()), str(compiled)]
        run = subprocess.run(invocation, text=True, capture_output=True, check=True)
        result = json.loads(run.stdout)
        for name, path in [("jpfi", args.input), ("fst", compiled)]:
            compressed = subprocess.run(["zstd", "-q", "-1", "-c", str(path)], capture_output=True, check=True)
            result[f"{name}_zstd1_bytes"] = len(compressed.stdout)
        result["fst_sha256"] = digest(compiled)
    (args.output / "report.json").write_text(json.dumps(result, indent=2) + "\n")
    root = Path(__file__).resolve().parent.parent
    paths = ["src/frequency.rs", "src/frequency/benchmark.rs", "scripts/frequency-fst-benchmark.py",
             "scripts/frequency-fst/src/main.rs", "scripts/frequency-fst/Cargo.toml", "scripts/frequency-fst/Cargo.lock"]
    manifest = {"platform": platform.platform(), "command": invocation,
                "binary_sha256": digest(args.binary), "jpfi_sha256": digest(args.input),
                "frequency_zip_sha256": digest(args.frequency_zip),
                "source_sha256": {path: digest(root / path) for path in paths},
                "fst_revision": subprocess.check_output(["git", "-C", str(root / "../04-storage-search/fst"), "rev-parse", "HEAD"], text=True).strip(),
                "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(),
                "report_sha256": digest(args.output / "report.json"),
                "limits": "resident payload estimate, not measured RSS or Wasm heap; normalized query keys; no production migration"}
    (args.output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
