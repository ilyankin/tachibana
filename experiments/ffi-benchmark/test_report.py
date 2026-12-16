#!/usr/bin/env python3
"""Unit tests for experiments/ffi-benchmark/report.py pair validation and aggregation."""
from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

import report


def base_android_manifest(variant: str, **overrides: object) -> dict:
    m = {
        "git_commit": "abc123",
        "variant": variant,
        "timestamp_utc": "2026-12-16T18:00:00+00:00",
        "platform": "android",
        "device": {
            "serial": "46181FDAQ005L1",
            "model": "Pixel 9",
            "hardware": "tokay",
            "abi": "arm64-v8a",
            "api": "37",
            "device_class": "physical_hardware",
        },
        "cases_sha256": "deadbeef",
        "analyzer_status": "unavailable",
        "suppress_errors": None,
        "apk_size_bytes": 10_000_000,
        "native_libraries_sha256": {
            "lib/arm64-v8a/libtachibana_ffi.so": "1111aaaa",
        },
        "native_libraries_size_bytes": {
            "lib/arm64-v8a/libtachibana_ffi.so": 6_471_496,
        },
        "build_settings": {
            "rustflags": "-C opt-level=s -C panic=abort",
            "lto": "thin",
            "codegen_units": 1,
            "r8_minify": False,
            "dispatcher_threads": 1,
            "aot_compile_mode": "speed",
        },
        "artifacts": {
            "warm_benchmark": f"{variant}-warm.json",
            "cold_start": f"{variant}-cold.json",
        },
    }
    m.update(overrides)
    return m


class ReportValidationTest(unittest.TestCase):
    def test_accepts_valid_android_pair(self) -> None:
        a = base_android_manifest("android-jna-033")
        b = base_android_manifest("android-jni-033")
        report.validate_pair(a, b)

    def test_rejects_mismatched_fixture_inputs(self) -> None:
        a = base_android_manifest("android-jna-033", cases_sha256="aaa")
        b = base_android_manifest("android-jni-033", cases_sha256="bbb")
        with self.assertRaisesRegex(report.PairValidationError, "cases_sha256"):
            report.validate_pair(a, b)

    def test_rejects_mismatched_platform_or_device_class(self) -> None:
        a = base_android_manifest("android-jna-033")
        b = base_android_manifest("android-jni-033")
        b["device"]["device_class"] = "emulator_non_hardware"
        with self.assertRaisesRegex(report.PairValidationError, "device.device_class"):
            report.validate_pair(a, b)

    def test_rejects_undeclared_build_setting_difference(self) -> None:
        a = base_android_manifest("android-jna")
        b = base_android_manifest("android-jna")
        b["build_settings"]["r8_minify"] = True
        with self.assertRaisesRegex(report.PairValidationError, "build_settings.r8_minify"):
            report.validate_pair(a, b)
        # Accepted when explicitly declared.
        report.validate_pair(a, b, declared_diffs={"build_settings.r8_minify"})

    def test_rejects_different_native_binary_for_same_binary_pair(self) -> None:
        a = base_android_manifest("android-jna")
        b = base_android_manifest("android-panama")
        b["native_libraries_sha256"]["lib/arm64-v8a/libtachibana_ffi.so"] = "2222bbbb"
        with self.assertRaisesRegex(report.PairValidationError, "native_libraries_sha256"):
            report.validate_pair(a, b)

    def test_percentiles_require_sufficient_observations(self) -> None:
        self.assertIsNone(report.safe_percentiles([1.0] * 50))
        pct = report.safe_percentiles([float(i) for i in range(1, 201)])
        self.assertIsNotNone(pct)
        self.assertEqual(pct["p50"], 100.0)
        self.assertEqual(pct["p95"], 190.0)
        self.assertEqual(pct["p99"], 198.0)

    def test_aggregate_alternating_android_pairs(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            pairs = []
            for idx in range(2):
                da = root / f"a{idx}"
                db = root / f"b{idx}"
                da.mkdir()
                db.mkdir()
                ts_a = "2026-12-16T18:00:00+00:00" if idx == 0 else "2026-12-16T18:05:00+00:00"
                ts_b = "2026-12-16T18:01:00+00:00" if idx == 0 else "2026-12-16T18:04:00+00:00"
                (da / "manifest.json").write_text(json.dumps(base_android_manifest("android-jna-033", timestamp_utc=ts_a)))
                (db / "manifest.json").write_text(json.dumps(base_android_manifest("android-jni-033", timestamp_utc=ts_b)))
                for d, var, med in ((da, "android-jna-033", 100_000.0), (db, "android-jni-033", 50_000.0)):
                    (d / f"{var}-warm.json").write_text(json.dumps({
                        "benchmarks": [{
                            "name": "ffiResolve",
                            "thermalThrottleSleepSeconds": 0,
                            "metrics": {
                                "timeNs": {"median": med, "minimum": med * 0.9, "maximum": med * 1.1, "runs": [med] * 50},
                                "allocationCount": {"median": 100.0},
                            },
                        }],
                    }))
                    (d / f"{var}-cold.json").write_text(json.dumps({"samples": [{"library_load_ns": 5_000_000}]}))
                pairs.append((da, db))

            summary = report.aggregate_pairs(pairs)
            self.assertTrue(summary.order_alternated)
            self.assertEqual(summary.thermal_throttled_pairs, 0)
            self.assertAlmostEqual(summary.workloads["ffiResolve"]["paired_speedup_a_over_b"], 2.0)


if __name__ == "__main__":
    unittest.main()
