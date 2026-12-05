#!/usr/bin/env python3
"""Horizon 3 performance protocol: one process per variant and round, alternating variant order.

Each run executes `examples/horizon3_perf.rs`, which warms every text before timing it. Peak RSS is read
with wait4 for that single process, so the extra memory of a policy is its RSS minus the RSS of the control
(`reader_extended` or `reader_contextual`) opened with the same store, frequency and analyzer.
Native only: this does not measure a WebAssembly linear heap.
"""

import argparse
import datetime
import hashlib
import json
import os
import platform
import statistics
import subprocess
import time
from pathlib import Path

# The controls are the profiles before decision 0039. `reader_extended` and `reader_contextual` are the profiles with
# the promoted policies, measured against them like every other variant.
EXTENDED = [
    "reader_extended_baseline",
    "reader_extended",
    "reader_extended_weighted_tie",
]
CONTEXTUAL = [
    "reader_contextual_baseline",
    "reader_contextual",
    "reader_contextual_name_filtered",
    "reader_contextual_weighted_tie",
    "reader_contextual_nested",
    "reader_contextual_final_pairs",
    "reader_contextual_without_final_pairs",
]
CONTROL = {"reader_extended_baseline": "reader_extended_baseline",
           "reader_contextual_baseline": "reader_contextual_baseline"}
P95_BUDGET = 1.20
RSS_BUDGET = 1.10


def digest(path):
    hasher = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def command(*args):
    return subprocess.check_output(args, text=True).strip()


def control_of(variant):
    if variant == "reader_contextual_final_pairs":
        return "reader_contextual_without_final_pairs"
    if variant == "reader_contextual_without_final_pairs":
        return variant
    return "reader_extended_baseline" if variant in EXTENDED else "reader_contextual_baseline"


def order(variants, round_index):
    """Rotate by round and reverse on odd rounds so that no variant is always first or last."""
    shift = round_index % len(variants)
    rotated = variants[shift:] + variants[:shift]
    if len(variants) == 2:
        return rotated
    return rotated[::-1] if round_index % 2 else rotated


def run_once(binary, variant, args, log):
    invocation = [
        str(binary), variant, str(args.store), str(args.dataset),
        str(args.frequency) if args.frequency else "-",
        str(args.context) if args.context else "-",
        str(args.warmups), str(args.repeats),
    ]
    out_path = args.output / "raw" / f"{variant}.stdout.tmp"
    with out_path.open("w") as stdout:
        with subprocess.Popen(invocation, stdout=stdout, stderr=log) as child:
            _, status, usage = os.wait4(child.pid, 0)
            child.returncode = os.waitstatus_to_exitcode(status)
    text = out_path.read_text()
    out_path.unlink()
    if child.returncode:
        raise SystemExit(f"{variant} exited with {child.returncode}; see {args.output / 'run.log'}")
    result = json.loads(text)
    result["peak_rss_bytes"] = usage.ru_maxrss * (1 if platform.system() == "Darwin" else 1024)
    return result


def spread(values):
    return (max(values) / min(values) - 1.0) if min(values) > 0 else None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/examples/horizon3_perf"))
    parser.add_argument("--store", type=Path, required=True)
    parser.add_argument("--dataset", type=Path, required=True)
    parser.add_argument("--frequency", type=Path)
    parser.add_argument("--context", type=Path)
    parser.add_argument("--context-edition")
    parser.add_argument("--context-version")
    parser.add_argument("--only", help="comma-separated variants to measure; their controls are always added")
    parser.add_argument("--rounds", type=int, default=7)
    parser.add_argument("--warmups", type=int, default=3)
    parser.add_argument("--repeats", type=int, default=5)
    parser.add_argument("--output", type=Path, required=True, help="new directory; existing runs are preserved")
    args = parser.parse_args()
    if args.rounds < 3:
        parser.error("use at least 3 rounds: the spread is meaningless below that")
    inputs = {"dataset": args.dataset, "frequency": args.frequency, "context": args.context}
    inputs = {name: path.resolve() for name, path in inputs.items() if path is not None}
    binary = args.binary.resolve()
    for path in [binary, args.store.resolve(), *inputs.values()]:
        if not path.exists():
            parser.error(f"missing path: {path}")
    if args.output.exists():
        parser.error("output directory already exists; choose a new run directory")
    args.store, args.dataset = args.store.resolve(), inputs["dataset"]
    args.frequency, args.context = inputs.get("frequency"), inputs.get("context")
    variants = EXTENDED + (CONTEXTUAL if args.context else [])
    if args.only:
        chosen = set(args.only.split(","))
        unknown = chosen - set(variants)
        if unknown:
            parser.error(f"unknown or unavailable variants: {sorted(unknown)}")
        controls = {control_of(variant) for variant in chosen}
        variants = [variant for variant in variants if variant in chosen or variant in controls]

    root = Path(__file__).resolve().parent.parent
    (args.output / "raw").mkdir(parents=True)
    args.output = args.output.resolve()
    manifest = {
        "recorded_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "base_commit": command("git", "-C", str(root), "rev-parse", "HEAD"),
        "git_status_short": command("git", "-C", str(root), "status", "--short"),
        "binary_sha256": digest(binary),
        "inputs": {name: {"path": str(path), "sha256": digest(path)} for name, path in inputs.items()},
        "store": str(args.store),
        "context_edition": args.context_edition,
        "context_version": args.context_version,
        "platform": platform.platform(),
        "rustc": command("rustc", "--version"),
        "rounds": args.rounds, "warmups": args.warmups, "repeats": args.repeats,
        "load_average_before": os.getloadavg(),
        "budgets": {"p95_ratio": P95_BUDGET, "rss_ratio": RSS_BUDGET},
        "scope": "native, one process per variant and round; not a WebAssembly heap measurement",
    }
    runs = {variant: [] for variant in variants}
    started = time.perf_counter()
    with (args.output / "run.log").open("w") as log:
        for round_index in range(args.rounds):
            sequence = order(variants, round_index)
            print(f"round {round_index + 1}/{args.rounds}: {' '.join(sequence)}", flush=True)
            for variant in sequence:
                result = run_once(binary, variant, args, log)
                result["round"] = round_index
                result["position_in_round"] = sequence.index(variant)
                runs[variant].append(result)
    manifest["elapsed_seconds"] = time.perf_counter() - started
    manifest["load_average_after"] = os.getloadavg()

    def med(variant, key):
        return statistics.median(run[key] for run in runs[variant])

    summary = {}
    for variant in variants:
        control = control_of(variant)
        entry = {
            key: med(variant, key)
            for key in ("engine_open_ms", "session_open_ms", "cold_first_query_ms", "warm_p50_ms",
                        "warm_p95_ms", "warm_mean_ms", "peak_rss_bytes", "candidates_generated",
                        "candidates_searched", "hits_returned", "texts_with_limits_reached")
        }
        entry["warm_p95_round_spread"] = spread([run["warm_p95_ms"] for run in runs[variant]])
        entry["warm_p50_round_spread"] = spread([run["warm_p50_ms"] for run in runs[variant]])
        entry["rss_round_spread"] = spread([run["peak_rss_bytes"] for run in runs[variant]])
        if variant != control and control in runs:
            # Paired by round: the control of the same round shares the machine state of that moment.
            p95 = [a["warm_p95_ms"] / b["warm_p95_ms"] for a, b in zip(runs[variant], runs[control])]
            p50 = [a["warm_p50_ms"] / b["warm_p50_ms"] for a, b in zip(runs[variant], runs[control])]
            rss = [a["peak_rss_bytes"] / b["peak_rss_bytes"] for a, b in zip(runs[variant], runs[control])]
            entry["vs_control"] = control
            entry["p95_ratio_median"], entry["p95_ratio_min"], entry["p95_ratio_max"] = (
                statistics.median(p95), min(p95), max(p95))
            entry["p50_ratio_median"] = statistics.median(p50)
            entry["rss_ratio_median"], entry["rss_ratio_min"], entry["rss_ratio_max"] = (
                statistics.median(rss), min(rss), max(rss))
            entry["session_open_delta_ms"] = med(variant, "session_open_ms") - med(control, "session_open_ms")
            entry["candidates_ratio"] = (
                med(variant, "candidates_generated") / med(control, "candidates_generated")
                if med(control, "candidates_generated") else None)
            # The budget is met only when the whole range of paired ratios stays inside it.
            entry["within_p95_budget"] = max(p95) <= P95_BUDGET
            entry["within_rss_budget"] = max(rss) <= RSS_BUDGET
        summary[variant] = entry
    report = {"manifest_ref": "manifest.json", "summary": summary, "runs": runs}
    (args.output / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    manifest["report_sha256"] = digest(args.output / "report.json")
    (args.output / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")
    (args.output / "raw").rmdir()

    print(f"{'variant':36} {'p50 ms':>8} {'p95 ms':>8} {'p95 x':>7} {'rss MiB':>8} {'rss x':>7} {'cand x':>7}")
    for variant, entry in summary.items():
        ratio = lambda key, fmt: format(entry[key], fmt) if key in entry and entry[key] is not None else "control"
        print(f"{variant:36} {entry['warm_p50_ms']:8.3f} {entry['warm_p95_ms']:8.3f} "
              f"{ratio('p95_ratio_median', '7.3f'):>7} {entry['peak_rss_bytes'] / 1048576:8.1f} "
              f"{ratio('rss_ratio_median', '7.3f'):>7} {ratio('candidates_ratio', '7.3f'):>7}")
    print(f"Saved {args.output / 'report.json'}")


if __name__ == "__main__":
    main()
