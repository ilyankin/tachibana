import copy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPT = Path(__file__).parents[1] / "check-api-baseline.py"
BASELINE_DIR = Path(__file__).parents[2] / "tests" / "fixtures" / "api-v2"


def minimal_baseline():
    rust = {
        "schema": "tachibana-rust-api-v2",
        "profiles": {
            "reader": {
                "exports": {
                    "tachibana::LookupSession": {
                        "kind": "struct",
                        "struct_kind": "plain",
                        "non_exhaustive": False,
                        "generics": "",
                        "has_private_fields": True,
                        "fields": {},
                        "methods": {
                            "at_utf16": "fn(&self, &str, usize) -> PositionQuery<'_>",
                            "prepare": "fn<'s>(&'s self, &'s str) -> Result<PreparedText<'s>, Error>",
                        },
                    },
                    "tachibana::ContextAnalyzer": {
                        "kind": "trait",
                        "is_unsafe": False,
                        "is_dyn_compatible": True,
                        "generics": "",
                        "supertraits": ["Send", "Sync", "fmt::Debug"],
                        "required_methods": {
                            "analyze": "fn(&self, &str) -> Result<ContextAnalysis, Box<dyn Error + Send + Sync>>",
                        },
                        "default_methods": {
                            "analyze_with_units": "fn(&self, &str) -> Result<ContextAnalysis, Box<dyn Error + Send + Sync>>",
                        },
                        "associated_types": {},
                        "associated_consts": {},
                    },
                    "tachibana::LookupOutcome": {
                        "kind": "enum",
                        "non_exhaustive": True,
                        "generics": "",
                        "variants": {"Found": "unit", "TokenOnly": "unit", "NoMatch": "unit"},
                        "methods": {},
                    },
                    "tachibana::contract::CoordinateUnit": {
                        "kind": "enum",
                        "non_exhaustive": False,
                        "generics": "",
                        "variants": {"Utf8Bytes": "unit", "Utf16CodeUnits": "unit"},
                        "methods": {},
                    },
                }
            }
        },
    }
    wire = {
        "schema": "tachibana-wire-and-reasons-v2",
        "contract_schema_version": 2,
        "rpc_protocol_version": 2,
        "browser_host_contract_schema_version": 2,
        "diagnostic_stages": ["Analysis", "Retrieval"],
        "diagnostic_reason_codes": ["AnalysisApplied", "DictionaryHit", "SelectedWord"],
        "wire_codes": {
            "ContractErrorCode": ["InvalidPosition", "StaleResolution", "ForeignResolution"],
            "CoordinateUnit": ["Utf8Bytes", "Utf16CodeUnits"],
        },
        "wire_defaults": {
            "ResolveRequest": {"schema_version": 2, "context": None, "max_words": None, "ruby": []},
            "JapaneseLookupOptions": {"limit": 20, "word_hits": 0},
        },
        "option_presets_v2": {
            "automatic": {"context": None, "max_words": None, "ruby": []},
        },
        "uniffi_defaults": {
            "ResolveRequest.context": "None",
            "ResolveRequest.ruby": "[]",
        },
    }
    clients = {
        "schema": "tachibana-client-declarations-v2",
        "wasm_ts": {
            "constants": {},
            "reexports": [],
            "types": {
                "ContractErrorCode": {"union": ['"ForeignResolution"', '"InvalidPosition"', '"StaleResolution"']},
            },
            "interfaces": {
                "ResolveRequest": {
                    "schema_version": {"optional": False, "type": "number"},
                    "context": {"optional": True, "type": "ContextMode | undefined"},
                }
            },
            "classes": {
                "WasmEngine": {
                    "resolve": "(request: any): any",
                    "lookup_words": "(request: any): any",
                }
            },
            "functions": {},
        },
        "npm_ts": {
            "client.d.ts": {
                "constants": {},
                "reexports": [],
                "types": {},
                "interfaces": {},
                "classes": {
                    "Tachibana": {
                        "resolve": "(input: ResolveInput): Promise<ResolveResponse>",
                        "lookupWords": "(input: ResolveInput): Promise<LookupWordsResponse>",
                    }
                },
                "functions": {},
            }
        },
        "uniffi_kotlin": {
            "data_classes": {
                "ResolveRequest": {
                    "schemaVersion": {"type": "kotlin.UInt", "default": None},
                    "context": {"type": "ContextMode?", "default": "null"},
                }
            },
            "enum_classes": {
                "ContractErrorCode": ["INVALID_POSITION", "STALE_RESOLUTION"],
            },
            "sealed_classes": {},
        },
        "uniffi_swift": {
            "structs": {
                "ResolveRequest": {
                    "fields": {"schemaVersion": "UInt32", "context": "ContextMode?"},
                    "init_params": {
                        "schemaVersion": {"type": "UInt32", "default": None},
                        "context": {"type": "ContextMode?", "default": "nil"},
                    },
                }
            },
            "enums": {
                "ContractErrorCode": {"invalidPosition": "unit", "staleResolution": "unit"},
            },
        },
    }
    return rust, wire, clients


class ApiBaselineTest(unittest.TestCase):
    def run_compare(self, baseline_tuple, current_tuple, expected_code):
        with tempfile.TemporaryDirectory() as tmp:
            bdir = Path(tmp) / "baseline"
            cdir = Path(tmp) / "current"
            bdir.mkdir()
            cdir.mkdir()
            for directory, (rust, wire, clients) in ((bdir, baseline_tuple), (cdir, current_tuple)):
                (directory / "rust-api.json").write_text(json.dumps(rust), encoding="utf-8")
                (directory / "wire-and-reasons.json").write_text(json.dumps(wire), encoding="utf-8")
                (directory / "client-declarations.json").write_text(json.dumps(clients), encoding="utf-8")
            result = subprocess.run(
                [sys.executable, str(SCRIPT), "compare", str(bdir), str(cdir)],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, expected_code, f"stdout={result.stdout}\nstderr={result.stderr}")
            return result.stderr

    def test_identical_baseline_succeeds(self):
        base = minimal_baseline()
        err = self.run_compare(base, copy.deepcopy(base), 0)
        self.assertEqual(err, "")

    def test_removed_method_fails(self):
        base = minimal_baseline()
        cur = copy.deepcopy(base)
        del cur[0]["profiles"]["reader"]["exports"]["tachibana::LookupSession"]["methods"]["at_utf16"]
        err = self.run_compare(base, cur, 1)
        self.assertIn("removed method `at_utf16`", err)

    def test_removed_client_method_fails(self):
        base = minimal_baseline()
        cur = copy.deepcopy(base)
        del cur[2]["npm_ts"]["client.d.ts"]["classes"]["Tachibana"]["lookupWords"]
        err = self.run_compare(base, cur, 1)
        self.assertIn("removed member `lookupWords`", err)

    def test_changed_wire_code_fails(self):
        base = minimal_baseline()
        cur = copy.deepcopy(base)
        cur[1]["wire_codes"]["ContractErrorCode"] = ["InvalidPosition", "ExpiredResolution", "ForeignResolution"]
        err = self.run_compare(base, cur, 1)
        self.assertIn("StaleResolution", err)

    def test_changed_diagnostic_reason_code_fails(self):
        base = minimal_baseline()
        cur = copy.deepcopy(base)
        cur[1]["diagnostic_reason_codes"] = ["AnalysisApplied", "DictionaryMatch", "SelectedWord"]
        err = self.run_compare(base, cur, 1)
        self.assertIn("DictionaryHit", err)

    def test_changed_wire_default_fails(self):
        base = minimal_baseline()
        cur = copy.deepcopy(base)
        cur[1]["wire_defaults"]["JapaneseLookupOptions"]["limit"] = 32
        err = self.run_compare(base, cur, 1)
        self.assertIn("JapaneseLookupOptions.limit", err)

    def test_compatible_added_method_and_additive_extensions_succeed(self):
        base = minimal_baseline()
        cur = copy.deepcopy(base)
        # Add inherent method on Rust struct
        cur[0]["profiles"]["reader"]["exports"]["tachibana::LookupSession"]["methods"]["at_bytes"] = (
            "fn(&self, &str, usize) -> PositionQuery<'_>"
        )
        # Add default method on public Rust trait
        cur[0]["profiles"]["reader"]["exports"]["tachibana::ContextAnalyzer"]["default_methods"]["supports_units"] = (
            "fn(&self) -> bool"
        )
        # Add variant to #[non_exhaustive] enum
        cur[0]["profiles"]["reader"]["exports"]["tachibana::LookupOutcome"]["variants"]["Partial"] = "unit"
        # Add diagnostic reason code & extensible wire code & optional wire default
        cur[1]["diagnostic_reason_codes"].append("NewDiagnosticReason")
        cur[1]["wire_codes"]["ContractErrorCode"].append("FutureErrorCode")
        cur[1]["wire_defaults"]["ResolveRequest"]["hint"] = None
        # Add client method, optional TS field, and defaulted Kotlin/Swift record fields
        cur[2]["npm_ts"]["client.d.ts"]["classes"]["Tachibana"]["warmup"] = "(): Promise<void>"
        cur[2]["wasm_ts"]["interfaces"]["ResolveRequest"]["hint"] = {"optional": True, "type": "string | undefined"}
        cur[2]["uniffi_kotlin"]["data_classes"]["ResolveRequest"]["hint"] = {
            "type": "kotlin.String?",
            "default": "null",
        }
        cur[2]["uniffi_swift"]["structs"]["ResolveRequest"]["fields"]["hint"] = "String?"
        cur[2]["uniffi_swift"]["structs"]["ResolveRequest"]["init_params"]["hint"] = {
            "type": "String?",
            "default": "nil",
        }
        err = self.run_compare(base, cur, 0)
        self.assertEqual(err, "")

    def test_added_required_trait_method_fails(self):
        base = minimal_baseline()
        cur = copy.deepcopy(base)
        cur[0]["profiles"]["reader"]["exports"]["tachibana::ContextAnalyzer"]["required_methods"]["version"] = (
            "fn(&self) -> u32"
        )
        err = self.run_compare(base, cur, 1)
        self.assertIn("added required method `version`", err)

    def test_added_variant_to_exhaustive_enum_fails(self):
        base = minimal_baseline()
        cur = copy.deepcopy(base)
        cur[0]["profiles"]["reader"]["exports"]["tachibana::contract::CoordinateUnit"]["variants"]["ScalarIndex"] = (
            "unit"
        )
        err = self.run_compare(base, cur, 1)
        self.assertIn("exhaustive enum", err)

    def test_added_required_uniffi_field_without_default_fails(self):
        base = minimal_baseline()
        cur = copy.deepcopy(base)
        cur[2]["uniffi_kotlin"]["data_classes"]["ResolveRequest"]["requiredFlag"] = {
            "type": "kotlin.Boolean",
            "default": None,
        }
        err = self.run_compare(base, cur, 1)
        self.assertIn("added required field `requiredFlag` without default", err)

    def test_frozen_api_v2_fixtures_are_self_consistent(self):
        if not (BASELINE_DIR / "rust-api.json").exists():
            self.skipTest("baseline fixtures not yet generated")
        result = subprocess.run(
            [sys.executable, str(SCRIPT), "compare", str(BASELINE_DIR), str(BASELINE_DIR)],
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_real_v2_baseline_rejects_removed_method_and_changed_wire_code_and_allows_added_method(self):
        if not (BASELINE_DIR / "rust-api.json").exists():
            self.skipTest("baseline fixtures not yet generated")
        rust_base = json.loads((BASELINE_DIR / "rust-api.json").read_text(encoding="utf-8"))
        wire_base = json.loads((BASELINE_DIR / "wire-and-reasons.json").read_text(encoding="utf-8"))
        clients_base = json.loads((BASELINE_DIR / "client-declarations.json").read_text(encoding="utf-8"))
        base = (rust_base, wire_base, clients_base)

        # 1. Removed real method must fail
        removed = copy.deepcopy(base)
        del removed[0]["profiles"]["reader"]["exports"]["tachibana::LookupSession"]["methods"]["at_utf16"]
        err = self.run_compare(base, removed, 1)
        self.assertIn("removed method `at_utf16`", err)

        # 2. Changed real wire code must fail
        changed_wire = copy.deepcopy(base)
        codes = changed_wire[1]["wire_codes"]["ContractErrorCode"]
        codes[codes.index("StaleResolution")] = "ExpiredResolution"
        err = self.run_compare(base, changed_wire, 1)
        self.assertIn("StaleResolution", err)

        # 3. Compatible added method on real Rust struct, trait default, and TS client must succeed
        added = copy.deepcopy(base)
        for prof in added[0]["profiles"].values():
            prof["exports"]["tachibana::LookupSession"]["methods"]["future_helper"] = "fn(&self) -> usize"
            prof["exports"]["tachibana::ContextAnalyzer"]["default_methods"]["future_hint"] = "fn(&self) -> bool"
        added[2]["npm_ts"]["client.d.ts"]["classes"]["Tachibana"]["futureHelper"] = "(): Promise<void>"
        err = self.run_compare(base, added, 0)
        self.assertEqual(err, "")


if __name__ == "__main__":
    unittest.main()
