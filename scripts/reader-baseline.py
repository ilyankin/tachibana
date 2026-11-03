#!/usr/bin/env python3
"""Run native reader-profile evaluation and save input, binary and source provenance."""

import argparse
import datetime
import hashlib
import json
import os
import platform
import subprocess
import time
from pathlib import Path


def digest(path):
    hasher = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def command(*args):
    return subprocess.check_output(args, text=True).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/jpdict"))
    parser.add_argument("--store", type=Path, required=True)
    parser.add_argument("--dataset", type=Path, required=True)
    parser.add_argument("--frequency", type=Path)
    parser.add_argument("--context", type=Path)
    parser.add_argument("--context-edition")
    parser.add_argument("--context-version")
    parser.add_argument("--filter-katakana-names", action="store_true")
    parser.add_argument("--transformation-costs", action="store_true")
    parser.add_argument("--boundary-ranking", action="store_true")
    parser.add_argument("--nested-context", action="store_true")
    parser.add_argument("--reading-ranking", action="store_true")
    parser.add_argument("--particle-pairs", action="store_true")
    parser.add_argument("--rendaku", action="store_true")
    parser.add_argument("--baseline", action="store_true")
    parser.add_argument("--output", type=Path, required=True, help="new directory; existing runs are preserved")
    args = parser.parse_args()
    if (args.filter_katakana_names or args.nested_context or args.reading_ranking
            or args.particle_pairs) and args.context is None:
        parser.error("--filter-katakana-names requires --context")
    binary = args.binary.resolve()
    inputs = {name: getattr(args, name).resolve() for name in ("dataset", "frequency", "context")
              if getattr(args, name) is not None}
    for path in [binary, *inputs.values()]:
        if not path.is_file():
            parser.error(f"missing file: {path}")
    if args.output.exists():
        parser.error("output directory already exists; choose a new run directory")
    root = Path(__file__).resolve().parent.parent
    paths = ["src", "scripts", "tests", "third_party/j-unimorph", "Cargo.toml", "Cargo.lock", "rustfmt.toml"]
    tracked = subprocess.check_output(["git", "ls-files", "-z", "--", *paths], cwd=root).split(b"\0")
    untracked = subprocess.check_output(
        ["git", "ls-files", "--others", "--exclude-standard", "-z", "--", *paths], cwd=root
    ).split(b"\0")
    sources = {name.decode(): digest(root / name.decode()) for name in sorted(set(tracked + untracked))
               if name and (root / name.decode()).is_file()}
    manifest = {
        "recorded_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "base_commit": command("git", "-C", str(root), "rev-parse", "HEAD"),
        "source_files_sha256": sources,
        "binary_sha256": digest(binary),
        "inputs": {name: {"path": str(path), "sha256": digest(path)} for name, path in inputs.items()},
        "context_edition": args.context_edition,
        "context_version": args.context_version,
        "platform": platform.platform(),
        "rustc": command("rustc", "--version"),
        "data_status": "regression; no new human annotation or independent holdout is implied",
    }
    if platform.system() == "Darwin":
        manifest["macos"] = command("sw_vers")
    args.output.mkdir(parents=True)
    report = (args.output / "report.json").resolve()
    invocation = [str(binary), "eval", str(args.store.resolve()), str(inputs["dataset"]),
                  "--reader-profiles", "--output", str(report)]
    for name in ("frequency", "context"):
        if name in inputs:
            invocation.extend([f"--{name}", str(inputs[name])])
    manifest["command"] = invocation
    if args.filter_katakana_names:
        invocation.append("--filter-katakana-names")
    if args.transformation_costs:
        invocation.append("--transformation-costs")
    if args.boundary_ranking:
        invocation.append("--boundary-ranking")
    if args.nested_context:
        invocation.append("--nested-context")
    if args.reading_ranking:
        invocation.append("--reading-ranking")
    if args.particle_pairs:
        invocation.append("--particle-pairs")
    if args.rendaku:
        invocation.append("--rendaku")
    if args.baseline:
        invocation.append("--baseline")
    start = time.perf_counter()
    peak_rss = None
    with (args.output / "run.log").open("w") as log:
        if hasattr(os, "wait4"):
            with subprocess.Popen(invocation, stdout=log, stderr=subprocess.STDOUT) as child:
                _, status, usage = os.wait4(child.pid, 0)
                child.returncode = os.waitstatus_to_exitcode(status)
                exit_code = child.returncode
                peak_rss = usage.ru_maxrss * (1 if platform.system() == "Darwin" else 1024)
        else:
            exit_code = subprocess.run(invocation, stdout=log, stderr=subprocess.STDOUT).returncode
    manifest["process_elapsed_seconds"] = time.perf_counter() - start
    manifest["exit_code"] = exit_code
    manifest["process_peak_rss_bytes"] = peak_rss
    manifest["memory_scope"] = "whole native eval subprocess including dictionaries and analyzer; not Wasm heap"
    if exit_code == 0:
        manifest["report_sha256"] = digest(report)
    (args.output / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")
    if exit_code:
        parser.exit(1, f"evaluation exited with {exit_code}; see {args.output / 'run.log'}\n")
    print(f"Saved {report}")


if __name__ == "__main__":
    main()
