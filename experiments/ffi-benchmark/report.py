#!/usr/bin/env python3
"""Validate and aggregate paired Task 7 FFI transport benchmark runs.

Rejects mismatched fixture inputs, platforms/devices, or undeclared build-setting differences
before computing paired differences, run-to-run spread, allocations, GC/thermal status, cold starts,
and per-ABI APK/library sizes.
"""
from __future__ import annotations

import argparse
import json
import math
import statistics
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Any


class PairValidationError(ValueError):
    """Raised when two benchmark runs cannot be validly paired."""


# Pairs whose two variants must load the exact same native library binary.
SAME_BINARY_PAIRS = {
    frozenset({"jvm-jna", "jvm-ffm"}),
    frozenset({"android-jna", "android-panama"}),
}


def load_manifest(run_dir: Path) -> dict[str, Any]:
    path = run_dir / "manifest.json"
    if not path.is_file():
        raise PairValidationError(f"Missing manifest.json in {run_dir}")
    return json.loads(path.read_text())


def _check_equal(
    field: str,
    val_a: Any,
    val_b: Any,
    declared_diffs: set[str],
    errors: list[str],
) -> None:
    if val_a != val_b and field not in declared_diffs:
        errors.append(f"Undeclared mismatch in {field!r}: {val_a!r} vs {val_b!r}")


def validate_pair(
    manifest_a: dict[str, Any],
    manifest_b: dict[str, Any],
    *,
    declared_diffs: set[str] | None = None,
    require_same_native_binary: bool | None = None,
) -> None:
    """Validate that manifest_a and manifest_b form a fair paired measurement."""
    declared = set(declared_diffs or ())
    errors: list[str] = []

    _check_equal("cases_sha256", manifest_a.get("cases_sha256"), manifest_b.get("cases_sha256"), declared, errors)
    _check_equal("analyzer_status", manifest_a.get("analyzer_status"), manifest_b.get("analyzer_status"), declared, errors)
    _check_equal("git_commit", manifest_a.get("git_commit"), manifest_b.get("git_commit"), declared, errors)

    plat_a = manifest_a.get("platform") or ("android" if "device" in manifest_a else None)
    plat_b = manifest_b.get("platform") or ("android" if "device" in manifest_b else None)
    _check_equal("platform", plat_a, plat_b, declared, errors)

    if plat_a == "android" and plat_b == "android":
        dev_a = manifest_a.get("device") or {}
        dev_b = manifest_b.get("device") or {}
        for key in ("model", "abi", "api", "device_class"):
            _check_equal(f"device.{key}", dev_a.get(key), dev_b.get(key), declared, errors)
        _check_equal("suppress_errors", manifest_a.get("suppress_errors"), manifest_b.get("suppress_errors"), declared, errors)
    elif plat_a == plat_b:
        _check_equal("arch", manifest_a.get("arch"), manifest_b.get("arch"), declared, errors)
        _check_equal("java_version", manifest_a.get("java_version"), manifest_b.get("java_version"), declared, errors)
        _check_equal("jmh_settings", manifest_a.get("jmh_settings"), manifest_b.get("jmh_settings"), declared, errors)

    # Compare build settings key-by-key so any undeclared compiler/R8/dispatcher diff is rejected.
    bs_a = manifest_a.get("build_settings") or {}
    bs_b = manifest_b.get("build_settings") or {}
    for key in sorted(set(bs_a) | set(bs_b)):
        _check_equal(f"build_settings.{key}", bs_a.get(key), bs_b.get(key), declared, errors)

    # For same-binary comparisons (e.g., jvm-jna vs jvm-ffm, android-jna vs android-panama),
    # enforce identical hashes on all shared Rust library names.
    pair_variants = frozenset({str(manifest_a.get("variant")), str(manifest_b.get("variant"))})
    check_same_bin = (
        require_same_native_binary
        if require_same_native_binary is not None
        else (pair_variants in SAME_BINARY_PAIRS)
    )
    if check_same_bin:
        libs_a = manifest_a.get("native_libraries_sha256") or {}
        libs_b = manifest_b.get("native_libraries_sha256") or {}
        shared = sorted(
            k for k in (set(libs_a) & set(libs_b))
            if "tachibana_ffi" in k or "ffi_bench_fixture" in k
        )
        if not shared:
            errors.append("Expected shared tachibana_ffi/ffi_bench_fixture native library hashes, found none")
        for lib in shared:
            _check_equal(f"native_libraries_sha256.{lib}", libs_a[lib], libs_b[lib], declared, errors)

    if errors:
        raise PairValidationError("; ".join(errors))


def safe_percentiles(samples: list[float], min_samples: int = 100) -> dict[str, float] | None:
    """Compute p50/p95/p99 ONLY for individual latency samples with sufficient observations."""
    if len(samples) < min_samples:
        return None
    s = sorted(samples)
    def pct(p: float) -> float:
        idx = min(len(s) - 1, max(0, math.ceil(p / 100.0 * len(s)) - 1))
        return s[idx]
    return {"n": len(s), "p50": pct(50), "p95": pct(95), "p99": pct(99)}


def _load_android_warm(run_dir: Path, manifest: dict[str, Any]) -> tuple[dict[str, dict[str, float]], float]:
    warm_name = (manifest.get("artifacts") or {}).get("warm_benchmark")
    if not warm_name:
        raise PairValidationError(f"Missing warm_benchmark artifact in {run_dir}")
    data = json.loads((run_dir / warm_name).read_text())
    metrics: dict[str, dict[str, float]] = {}
    max_thermal_s = 0.0
    for b in data.get("benchmarks", []):
        name = b["name"]
        time_m = b["metrics"]["timeNs"]
        alloc_m = b["metrics"].get("allocationCount") or {}
        thermal = float(b.get("thermalThrottleSleepSeconds") or 0.0)
        max_thermal_s = max(max_thermal_s, thermal)
        metrics[name] = {
            "median_ns": float(time_m["median"]),
            "min_ns": float(time_m["minimum"]),
            "max_ns": float(time_m["maximum"]),
            "runs_count": float(len(time_m.get("runs") or [])),
            "alloc_count": float(alloc_m.get("median") or 0.0),
            "thermal_s": thermal,
        }
    return metrics, max_thermal_s


def _load_android_cold(run_dir: Path, manifest: dict[str, Any]) -> dict[str, float]:
    cold_name = (manifest.get("artifacts") or {}).get("cold_start")
    if not cold_name:
        return {}
    samples = json.loads((run_dir / cold_name).read_text()).get("samples") or []
    if not samples:
        return {}
    out: dict[str, float] = {"samples": float(len(samples))}
    for field in ("library_load_ns", "engine_open_ns", "first_lookup_ns", "total_cold_ns"):
        vals = [float(s[field]) for s in samples if field in s]
        if vals:
            out[f"{field}_median"] = statistics.median(vals)
    return out


def _load_jmh(run_dir: Path, manifest: dict[str, Any]) -> dict[str, dict[str, float]]:
    jmh_name = (manifest.get("artifacts") or {}).get("jmh")
    if not jmh_name:
        raise PairValidationError(f"Missing jmh artifact in {run_dir}")
    rows = json.loads((run_dir / jmh_name).read_text())
    metrics: dict[str, dict[str, float]] = {}
    for row in rows:
        short = row["benchmark"].rsplit(".", 1)[-1]
        pm = row["primaryMetric"]
        sec = row.get("secondaryMetrics") or {}
        alloc_norm = (sec.get("gc.alloc.rate.norm") or {}).get("score", 0.0)
        gc_count = (sec.get("gc.count") or {}).get("score", 0.0)
        raw_iters = [v for fork in pm.get("rawData", []) for v in fork]
        metrics[short] = {
            "batch_avg_ns": float(pm["score"]),
            "score_error_ns": float(pm.get("scoreError") or 0.0),
            "iter_count": float(len(raw_iters)),
            "alloc_bytes_per_op": float(alloc_norm),
            "gc_count": float(gc_count),
        }
    return metrics


@dataclass
class PairSummary:
    platform: str
    variant_a: str
    variant_b: str
    pair_count: int
    order_alternated: bool
    thermal_throttled_pairs: int
    workloads: dict[str, dict[str, Any]]
    cold_start: dict[str, Any]
    packaging: dict[str, Any]


def aggregate_pairs(
    pairs: list[tuple[Path, Path]],
    *,
    declared_diffs: set[str] | None = None,
) -> PairSummary:
    if not pairs:
        raise PairValidationError("At least one pair is required")

    manifests_a = [load_manifest(a) for a, _ in pairs]
    manifests_b = [load_manifest(b) for _, b in pairs]
    for ma, mb in zip(manifests_a, manifests_b):
        validate_pair(ma, mb, declared_diffs=declared_diffs)

    # Also ensure all A runs share consistent metadata/platform and all B runs do too.
    for ma in manifests_a[1:]:
        validate_pair(manifests_a[0], ma, declared_diffs=declared_diffs, require_same_native_binary=False)
    for mb in manifests_b[1:]:
        validate_pair(manifests_b[0], mb, declared_diffs=declared_diffs, require_same_native_binary=False)

    plat = manifests_a[0].get("platform") or ("android" if "device" in manifests_a[0] else "jvm")
    variant_a = str(manifests_a[0]["variant"])
    variant_b = str(manifests_b[0]["variant"])

    # Detect whether pair timestamps alternated A->B and B->A.
    orders = [
        "AB" if str(ma.get("timestamp_utc", "")) <= str(mb.get("timestamp_utc", "")) else "BA"
        for ma, mb in zip(manifests_a, manifests_b)
    ]
    alternated = len(set(orders)) > 1

    workloads: dict[str, dict[str, Any]] = {}
    cold_summary: dict[str, Any] = {}
    packaging: dict[str, Any] = {}
    throttled_pairs = 0

    if plat == "android":
        per_pair_a = []
        per_pair_b = []
        colds_a = []
        colds_b = []
        for (da, db), ma, mb in zip(pairs, manifests_a, manifests_b):
            wa, ta = _load_android_warm(da, ma)
            wb, tb = _load_android_warm(db, mb)
            if ta > 0.0 or tb > 0.0:
                throttled_pairs += 1
            per_pair_a.append(wa)
            per_pair_b.append(wb)
            colds_a.append(_load_android_cold(da, ma))
            colds_b.append(_load_android_cold(db, mb))

        common_names = sorted(set(per_pair_a[0]).intersection(*(x.keys() for x in per_pair_a + per_pair_b)))
        for name in common_names:
            a_vals = [x[name]["median_ns"] for x in per_pair_a]
            b_vals = [x[name]["median_ns"] for x in per_pair_b]
            ratios = [a / b if b > 0 else 0.0 for a, b in zip(a_vals, b_vals)]
            deltas = [b - a for a, b in zip(a_vals, b_vals)]
            a_med = statistics.median(a_vals)
            b_med = statistics.median(b_vals)
            a_spread_pct = ((max(a_vals) - min(a_vals)) / a_med * 100.0) if a_med > 0 else 0.0
            b_spread_pct = ((max(b_vals) - min(b_vals)) / b_med * 100.0) if b_med > 0 else 0.0
            workloads[name] = {
                "metric_kind": "androidx_batch_median_ns",
                "pairs": len(pairs),
                "runs_per_pair": int(per_pair_a[0][name]["runs_count"]),
                "a_median_ns": round(a_med, 1),
                "a_spread_pct": round(a_spread_pct, 2),
                "b_median_ns": round(b_med, 1),
                "b_spread_pct": round(b_spread_pct, 2),
                "paired_delta_median_ns": round(statistics.median(deltas), 1),
                "paired_speedup_a_over_b": round(statistics.median(ratios), 3),
                "a_alloc_count": round(statistics.median([x[name]["alloc_count"] for x in per_pair_a]), 1),
                "b_alloc_count": round(statistics.median([x[name]["alloc_count"] for x in per_pair_b]), 1),
            }

        for field in ("library_load_ns_median", "engine_open_ns_median", "first_lookup_ns_median", "total_cold_ns_median"):
            va = [c[field] for c in colds_a if field in c]
            vb = [c[field] for c in colds_b if field in c]
            if va and vb:
                cold_summary[field.removesuffix("_median")] = {
                    "a_median_ns": round(statistics.median(va), 1),
                    "b_median_ns": round(statistics.median(vb), 1),
                    "total_cold_samples_each": int(sum(c.get("samples", 0) for c in colds_a)),
                }

        packaging = {
            "a_apk_size_bytes": manifests_a[0].get("apk_size_bytes"),
            "b_apk_size_bytes": manifests_b[0].get("apk_size_bytes"),
            "a_native_sizes": manifests_a[0].get("native_libraries_size_bytes"),
            "b_native_sizes": manifests_b[0].get("native_libraries_size_bytes"),
        }
    else:
        per_pair_a = [_load_jmh(da, ma) for (da, _), ma in zip(pairs, manifests_a)]
        per_pair_b = [_load_jmh(db, mb) for (_, db), mb in zip(pairs, manifests_b)]
        common_names = sorted(set(per_pair_a[0]).intersection(*(x.keys() for x in per_pair_a + per_pair_b)))
        for name in common_names:
            a_vals = [x[name]["batch_avg_ns"] for x in per_pair_a]
            b_vals = [x[name]["batch_avg_ns"] for x in per_pair_b]
            ratios = [a / b if b > 0 else 0.0 for a, b in zip(a_vals, b_vals)]
            deltas = [b - a for a, b in zip(a_vals, b_vals)]
            a_med = statistics.median(a_vals)
            b_med = statistics.median(b_vals)
            a_spread_pct = ((max(a_vals) - min(a_vals)) / a_med * 100.0) if a_med > 0 else 0.0
            b_spread_pct = ((max(b_vals) - min(b_vals)) / b_med * 100.0) if b_med > 0 else 0.0
            workloads[name] = {
                "metric_kind": "jmh_batch_avg_ns",
                "pairs": len(pairs),
                "iters_per_pair": int(per_pair_a[0][name]["iter_count"]),
                "a_median_ns": round(a_med, 2),
                "a_spread_pct": round(a_spread_pct, 2),
                "b_median_ns": round(b_med, 2),
                "b_spread_pct": round(b_spread_pct, 2),
                "paired_delta_median_ns": round(statistics.median(deltas), 2),
                "paired_speedup_a_over_b": round(statistics.median(ratios), 3),
                "a_alloc_bytes_per_op": round(statistics.median([x[name]["alloc_bytes_per_op"] for x in per_pair_a]), 1),
                "b_alloc_bytes_per_op": round(statistics.median([x[name]["alloc_bytes_per_op"] for x in per_pair_b]), 1),
                "a_gc_count_median": round(statistics.median([x[name]["gc_count"] for x in per_pair_a]), 1),
                "b_gc_count_median": round(statistics.median([x[name]["gc_count"] for x in per_pair_b]), 1),
            }

    return PairSummary(
        platform=plat,
        variant_a=variant_a,
        variant_b=variant_b,
        pair_count=len(pairs),
        order_alternated=alternated,
        thermal_throttled_pairs=throttled_pairs,
        workloads=workloads,
        cold_start=cold_summary,
        packaging=packaging,
    )


def format_markdown(summary: PairSummary) -> str:
    lines = [
        f"### Paired comparison: `{summary.variant_a}` (A) vs `{summary.variant_b}` (B) on `{summary.platform}`",
        "",
        f"- Pairs: `{summary.pair_count}` (alternated order: `{summary.order_alternated}`, thermal-throttled pairs: `{summary.thermal_throttled_pairs}`)",
        "",
    ]
    if summary.platform == "android":
        lines.append("| Workload | A median (µs) | A spread | B median (µs) | B spread | Speedup (A/B) | A allocs | B allocs |")
        lines.append("|---|---:|---:|---:|---:|---:|---:|---:|")
        for name, w in summary.workloads.items():
            lines.append(
                f"| `{name}` | {w['a_median_ns']/1000:.2f} | {w['a_spread_pct']:.1f}% | "
                f"{w['b_median_ns']/1000:.2f} | {w['b_spread_pct']:.1f}% | "
                f"{w['paired_speedup_a_over_b']:.2f}x | {w['a_alloc_count']:.0f} | {w['b_alloc_count']:.0f} |"
            )
    else:
        lines.append("| Workload | A avg (µs) | A spread | B avg (µs) | B spread | Speedup (A/B) | A B/op | B B/op |")
        lines.append("|---|---:|---:|---:|---:|---:|---:|---:|")
        for name, w in summary.workloads.items():
            lines.append(
                f"| `{name}` | {w['a_median_ns']/1000:.3f} | {w['a_spread_pct']:.1f}% | "
                f"{w['b_median_ns']/1000:.3f} | {w['b_spread_pct']:.1f}% | "
                f"{w['paired_speedup_a_over_b']:.2f}x | {w['a_alloc_bytes_per_op']:.0f} | {w['b_alloc_bytes_per_op']:.0f} |"
            )
    return "\n".join(lines) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Validate and summarize paired Task 7 benchmark runs.")
    parser.add_argument(
        "--pair",
        nargs=2,
        action="append",
        metavar=("RUN_A", "RUN_B"),
        required=True,
        help="Pair of run directories under data/evaluation/ffi-benchmark/.",
    )
    parser.add_argument(
        "--declare-diff",
        action="append",
        default=[],
        help="Explicitly declared manifest field difference allowed in this comparison (e.g. build_settings.r8_minify).",
    )
    parser.add_argument("--json-out", type=Path, help="Optional path to write JSON summary.")
    parser.add_argument("--markdown-out", type=Path, help="Optional path to write Markdown table.")
    args = parser.parse_args(argv)

    pairs = [(Path(a), Path(b)) for a, b in args.pair]
    try:
        summary = aggregate_pairs(pairs, declared_diffs=set(args.declare_diff))
    except PairValidationError as exc:
        sys.stderr.write(f"PAIR VALIDATION FAILED: {exc}\n")
        return 2

    md = format_markdown(summary)
    sys.stdout.write(md)
    if args.markdown_out:
        args.markdown_out.write_text(md)
    if args.json_out:
        args.json_out.write_text(json.dumps(summary.__dict__, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
