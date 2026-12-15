#!/usr/bin/env python3
"""Freeze and verify the Tachibana 2.0 SemVer baseline across Rust, wire, and client surfaces.

Modes:
  check   Extract current surfaces and verify SemVer compatibility against tests/fixtures/api-v2/.
  update  Explicitly regenerate baseline files in tests/fixtures/api-v2/ for reviewed API changes.
  compare Compare two baseline directories directly (used by unit tests and offline checks).
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_BASELINE_DIR = REPO_ROOT / "tests" / "fixtures" / "api-v2"

# SemVer-covered feature profiles for the root `tachibana` crate (`eval` is #[doc(hidden)] and excluded).
RUST_PROFILES: dict[str, list[str]] = {
    "reader": ["--no-default-features"],
    "import": ["--no-default-features", "--features", "import"],
    "zstd-c": ["--no-default-features", "--features", "zstd-c"],
    "typescript": ["--no-default-features", "--features", "typescript"],
    "uniffi": ["--no-default-features", "--features", "uniffi"],
    "public-all": ["--no-default-features", "--features", "import,zstd-c,typescript,uniffi"],
}

# Wire enums whose variant set is intentionally closed (exhaustive) in v2.
EXHAUSTIVE_WIRE_ENUMS = frozenset({"CoordinateUnit", "FrequencyMode"})


def write_json(path: Path, data: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False, sort_keys=True) + "\n", encoding="utf-8")


def read_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


# ---------------------------------------------------------------------------
# Rust public API extraction from rustdoc JSON
# ---------------------------------------------------------------------------


def has_attr(item: dict[str, Any], name: str) -> bool:
    for attr in item.get("attrs", []):
        if attr == name:
            return True
        if isinstance(attr, dict) and name in attr:
            return True
        if isinstance(attr, dict) and "other" in attr and name in str(attr["other"]):
            return True
    return False


def is_doc_hidden(item: dict[str, Any]) -> bool:
    for attr in item.get("attrs", []):
        if isinstance(attr, str) and "doc(hidden)" in attr:
            return True
        if isinstance(attr, dict) and "doc(hidden)" in json.dumps(attr):
            return True
    return False


def format_path(path_obj: dict[str, Any]) -> str:
    base = path_obj["path"]
    args = path_obj.get("args")
    if not args:
        return base
    return f"{base}{format_generic_args(args)}"


def format_generic_args(args: Any) -> str:
    if args == "return_type_notation":
        return "(..)"
    if isinstance(args, dict) and "angle_bracketed" in args:
        ab = args["angle_bracketed"]
        parts: list[str] = []
        for arg in ab.get("args", []):
            if arg == "infer":
                parts.append("_")
            elif "lifetime" in arg:
                parts.append(arg["lifetime"])
            elif "type" in arg:
                parts.append(format_type(arg["type"]))
            elif "const" in arg:
                parts.append(arg["const"].get("value") or arg["const"]["expr"])
        for c in ab.get("constraints", []):
            cname = c["name"]
            cargs = format_generic_args(c["args"]) if c.get("args") else ""
            binding = c["binding"]
            if "equality" in binding:
                rhs = binding["equality"]
                val = format_type(rhs["type"]) if "type" in rhs else (rhs["constant"].get("value") or rhs["constant"]["expr"])
                parts.append(f"{cname}{cargs} = {val}")
            elif "constraint" in binding:
                bounds = " + ".join(format_bound(b) for b in binding["constraint"])
                parts.append(f"{cname}{cargs}: {bounds}")
        return f"<{', '.join(parts)}>" if parts else ""
    if isinstance(args, dict) and "parenthesized" in args:
        p = args["parenthesized"]
        inputs = ", ".join(format_type(t) for t in p.get("inputs", []))
        out = p.get("output")
        return f"({inputs}) -> {format_type(out)}" if out else f"({inputs})"
    return ""


def format_bound(bound: dict[str, Any]) -> str:
    if "trait_bound" in bound:
        tb = bound["trait_bound"]
        prefix = ""
        mod = tb.get("modifier", "none")
        if mod == "maybe":
            prefix = "?"
        elif mod == "maybe_const":
            prefix = "~const "
        gp = format_generic_params(tb.get("generic_params", []))
        hrtb = f"for<{gp}> " if gp else ""
        return f"{hrtb}{prefix}{format_path(tb['trait'])}"
    if "outlives" in bound:
        return bound["outlives"]
    if "use" in bound:
        return f"use<{', '.join(bound['use'])}>"
    return json.dumps(bound, sort_keys=True)


def format_generic_param(param: dict[str, Any]) -> str:
    name = param["name"]
    kind = param["kind"]
    if "lifetime" in kind:
        outlives = kind["lifetime"].get("outlives", [])
        return f"{name}: {' + '.join(outlives)}" if outlives else name
    if "type" in kind:
        t = kind["type"]
        if t.get("is_synthetic"):
            return ""
        bounds = [format_bound(b) for b in t.get("bounds", [])]
        res = f"{name}: {' + '.join(bounds)}" if bounds else name
        if t.get("default") is not None:
            res += f" = {format_type(t['default'])}"
        return res
    if "const" in kind:
        c = kind["const"]
        res = f"const {name}: {format_type(c['type'])}"
        if c.get("default") is not None:
            res += f" = {c['default']}"
        return res
    return name


def format_generic_params(params: list[dict[str, Any]]) -> str:
    rendered = [p for p in (format_generic_param(x) for x in params) if p]
    return ", ".join(rendered)


def format_where_predicates(preds: list[dict[str, Any]]) -> str:
    parts: list[str] = []
    for pred in preds:
        if "bound_predicate" in pred:
            bp = pred["bound_predicate"]
            gp = format_generic_params(bp.get("generic_params", []))
            hrtb = f"for<{gp}> " if gp else ""
            bounds = " + ".join(format_bound(b) for b in bp.get("bounds", []))
            parts.append(f"{hrtb}{format_type(bp['type'])}: {bounds}")
        elif "lifetime_predicate" in pred:
            lp = pred["lifetime_predicate"]
            parts.append(f"{lp['lifetime']}: {' + '.join(lp.get('outlives', []))}")
        elif "eq_predicate" in pred:
            eq = pred["eq_predicate"]
            rhs = eq["rhs"]
            val = format_type(rhs["type"]) if "type" in rhs else (rhs["constant"].get("value") or rhs["constant"]["expr"])
            parts.append(f"{format_type(eq['lhs'])} = {val}")
    return f" where {', '.join(parts)}" if parts else ""


def format_generics(generics: dict[str, Any]) -> str:
    params = format_generic_params(generics.get("params", []))
    where = format_where_predicates(generics.get("where_predicates", []))
    angle = f"<{params}>" if params else ""
    return f"{angle}{where}"


def format_type(ty: Any) -> str:
    if ty == "infer":
        return "_"
    if not isinstance(ty, dict):
        return str(ty)
    if "primitive" in ty:
        return ty["primitive"]
    if "generic" in ty:
        return ty["generic"]
    if "resolved_path" in ty:
        return format_path(ty["resolved_path"])
    if "borrowed_ref" in ty:
        ref = ty["borrowed_ref"]
        lt = f"{ref['lifetime']} " if ref.get("lifetime") else ""
        mut = "mut " if ref.get("is_mutable") else ""
        return f"&{lt}{mut}{format_type(ref['type'])}"
    if "raw_pointer" in ty:
        ptr = ty["raw_pointer"]
        mut = "mut" if ptr.get("is_mutable") else "const"
        return f"*{mut} {format_type(ptr['type'])}"
    if "slice" in ty:
        return f"[{format_type(ty['slice'])}]"
    if "array" in ty:
        arr = ty["array"]
        return f"[{format_type(arr['type'])}; {arr['len']}]"
    if "tuple" in ty:
        elems = [format_type(t) for t in ty["tuple"]]
        if len(elems) == 1:
            return f"({elems[0]},)"
        return f"({', '.join(elems)})"
    if "impl_trait" in ty:
        bounds = " + ".join(format_bound(b) for b in ty["impl_trait"])
        return f"impl {bounds}"
    if "dyn_trait" in ty:
        dt = ty["dyn_trait"]
        traits: list[str] = []
        for pt in dt.get("traits", []):
            gp = format_generic_params(pt.get("generic_params", []))
            hrtb = f"for<{gp}> " if gp else ""
            traits.append(f"{hrtb}{format_path(pt['trait'])}")
        if dt.get("lifetime"):
            traits.append(dt["lifetime"])
        return f"dyn {' + '.join(traits)}"
    if "qualified_path" in ty:
        qp = ty["qualified_path"]
        self_ty = format_type(qp["self_type"])
        tr = qp.get("trait")
        args = format_generic_args(qp["args"]) if qp.get("args") else ""
        if tr:
            return f"<{self_ty} as {format_path(tr)}>::{qp['name']}{args}"
        return f"{self_ty}::{qp['name']}{args}"
    if "function_pointer" in ty:
        fp = ty["function_pointer"]
        gp = format_generic_params(fp.get("generic_params", []))
        hrtb = f"for<{gp}> " if gp else ""
        hdr = fp.get("header", {})
        unsafe = "unsafe " if hdr.get("is_unsafe") else ""
        abi = hdr.get("abi", "Rust")
        abi_str = "" if abi == "Rust" else f'extern "{abi}" '
        sig = fp["sig"]
        inputs = ", ".join(format_type(t) for _, t in sig.get("inputs", []))
        out = f" -> {format_type(sig['output'])}" if sig.get("output") else ""
        return f"{hrtb}{unsafe}{abi_str}fn({inputs}){out}"
    if "pat" in ty:
        return format_type(ty["pat"]["type"])
    return json.dumps(ty, sort_keys=True)


def format_fn_signature(fn_inner: dict[str, Any]) -> str:
    hdr = fn_inner.get("header", {})
    quals: list[str] = []
    if hdr.get("is_const"):
        quals.append("const")
    if hdr.get("is_async"):
        quals.append("async")
    if hdr.get("is_unsafe"):
        quals.append("unsafe")
    abi = hdr.get("abi", "Rust")
    if abi != "Rust":
        quals.append(f'extern "{abi}"')
    prefix = (" ".join(quals) + " ") if quals else ""

    generics = fn_inner.get("generics", {})
    params = format_generic_params(generics.get("params", []))
    angle = f"<{params}>" if params else ""
    where = format_where_predicates(generics.get("where_predicates", []))

    sig = fn_inner["sig"]
    inputs: list[str] = []
    for idx_arg, (arg_name, arg_ty) in enumerate(sig.get("inputs", [])):
        rendered_ty = format_type(arg_ty)
        if idx_arg == 0 and arg_name == "self":
            if rendered_ty == "Self":
                inputs.append("self")
            elif rendered_ty == "&Self":
                inputs.append("&self")
            elif rendered_ty == "&mut Self":
                inputs.append("&mut self")
            else:
                inputs.append(f"self: {rendered_ty}")
        else:
            # Parameter names are not part of Rust SemVer; only types matter.
            inputs.append(rendered_ty)
    if sig.get("is_c_variadic"):
        inputs.append("...")
    out = f" -> {format_type(sig['output'])}" if sig.get("output") else ""
    return f"{prefix}fn{angle}({', '.join(inputs)}){out}{where}"


def extract_inherent_methods(item_inner: dict[str, Any], index: dict[str, Any]) -> dict[str, str]:
    methods: dict[str, str] = {}
    for impl_id in item_inner.get("impls", []):
        imp = index.get(str(impl_id))
        if not imp or "impl" not in imp.get("inner", {}):
            continue
        impl_inner = imp["inner"]["impl"]
        if impl_inner.get("trait") is not None:
            continue
        impl_generics = format_generics(impl_inner.get("generics", {}))
        for member_id in impl_inner.get("items", []):
            member = index.get(str(member_id))
            if not member or is_doc_hidden(member):
                continue
            if member.get("visibility") != "public":
                continue
            minner = member.get("inner", {})
            if "function" in minner:
                sig = format_fn_signature(minner["function"])
                if impl_generics:
                    sig = f"[impl{impl_generics}] {sig}"
                methods[member["name"]] = sig
            elif "assoc_const" in minner:
                ac = minner["assoc_const"]
                methods[f"const {member['name']}"] = f"{format_type(ac['type'])} = {ac.get('value', '')}"
    return dict(sorted(methods.items()))


def extract_struct_summary(item: dict[str, Any], index: dict[str, Any]) -> dict[str, Any]:
    inner = item["inner"]["struct"]
    kind = inner["kind"]
    fields: dict[str, str] = {}
    has_private_fields = False
    struct_kind = "plain"
    if kind == "unit":
        struct_kind = "unit"
    elif "tuple" in kind:
        struct_kind = "tuple"
        for i, fid in enumerate(kind["tuple"]):
            if fid is None:
                has_private_fields = True
            else:
                fitem = index[str(fid)]
                if is_doc_hidden(fitem):
                    has_private_fields = True
                else:
                    fields[str(i)] = format_type(fitem["inner"]["struct_field"])
    elif "plain" in kind:
        struct_kind = "plain"
        has_private_fields = bool(kind["plain"].get("has_stripped_fields", False))
        for fid in kind["plain"].get("fields", []):
            fitem = index.get(str(fid))
            if not fitem or is_doc_hidden(fitem):
                has_private_fields = True
                continue
            fields[fitem["name"]] = format_type(fitem["inner"]["struct_field"])

    return {
        "kind": "struct",
        "struct_kind": struct_kind,
        "non_exhaustive": has_attr(item, "non_exhaustive"),
        "generics": format_generics(inner.get("generics", {})),
        "has_private_fields": has_private_fields,
        "fields": dict(sorted(fields.items())),
        "methods": extract_inherent_methods(inner, index),
    }


def extract_enum_summary(item: dict[str, Any], index: dict[str, Any]) -> dict[str, Any]:
    inner = item["inner"]["enum"]
    variants: dict[str, Any] = {}
    for vid in inner.get("variants", []):
        vitem = index.get(str(vid))
        if not vitem or is_doc_hidden(vitem):
            continue
        vkind = vitem["inner"]["variant"]["kind"]
        if vkind == "plain":
            vshape: Any = "unit"
        elif "tuple" in vkind:
            vshape = {
                "tuple": [
                    format_type(index[str(fid)]["inner"]["struct_field"]) if fid is not None else "_"
                    for fid in vkind["tuple"]
                ]
            }
        elif "struct" in vkind:
            vfields = {}
            for fid in vkind["struct"].get("fields", []):
                fitem = index[str(fid)]
                vfields[fitem["name"]] = format_type(fitem["inner"]["struct_field"])
            vshape = {
                "struct": dict(sorted(vfields.items())),
                "non_exhaustive": has_attr(vitem, "non_exhaustive"),
            }
        else:
            vshape = str(vkind)
        variants[vitem["name"]] = vshape

    return {
        "kind": "enum",
        "non_exhaustive": has_attr(item, "non_exhaustive"),
        "generics": format_generics(inner.get("generics", {})),
        "variants": dict(sorted(variants.items())),
        "methods": extract_inherent_methods(inner, index),
    }


def extract_trait_summary(item: dict[str, Any], index: dict[str, Any]) -> dict[str, Any]:
    inner = item["inner"]["trait"]
    required_methods: dict[str, str] = {}
    default_methods: dict[str, str] = {}
    assoc_types: dict[str, Any] = {}
    assoc_consts: dict[str, Any] = {}

    for mid in inner.get("items", []):
        m = index.get(str(mid))
        if not m or is_doc_hidden(m):
            continue
        minner = m["inner"]
        if "function" in minner:
            fn = minner["function"]
            sig = format_fn_signature(fn)
            if fn.get("has_body"):
                default_methods[m["name"]] = sig
            else:
                required_methods[m["name"]] = sig
        elif "assoc_type" in minner:
            at = minner["assoc_type"]
            assoc_types[m["name"]] = {
                "bounds": [format_bound(b) for b in at.get("bounds", [])],
                "default": format_type(at["type"]) if at.get("type") else None,
            }
        elif "assoc_const" in minner:
            ac = minner["assoc_const"]
            assoc_consts[m["name"]] = {
                "type": format_type(ac["type"]),
                "default": ac.get("value"),
            }

    return {
        "kind": "trait",
        "is_unsafe": bool(inner.get("is_unsafe", False)),
        "is_dyn_compatible": bool(inner.get("is_dyn_compatible", False)),
        "generics": format_generics(inner.get("generics", {})),
        "supertraits": sorted(format_bound(b) for b in inner.get("bounds", [])),
        "required_methods": dict(sorted(required_methods.items())),
        "default_methods": dict(sorted(default_methods.items())),
        "associated_types": dict(sorted(assoc_types.items())),
        "associated_consts": dict(sorted(assoc_consts.items())),
    }


def extract_item_summary(item: dict[str, Any], index: dict[str, Any]) -> dict[str, Any] | None:
    inner = item["inner"]
    kind = next(iter(inner))
    if kind == "struct":
        return extract_struct_summary(item, index)
    if kind == "enum":
        return extract_enum_summary(item, index)
    if kind == "trait":
        return extract_trait_summary(item, index)
    if kind == "function":
        return {"kind": "function", "signature": format_fn_signature(inner["function"])}
    if kind == "constant":
        c = inner["constant"]
        return {
            "kind": "constant",
            "type": format_type(c["type"]),
            "value": c["const"].get("value") or c["const"].get("expr"),
        }
    if kind == "type_alias":
        ta = inner["type_alias"]
        return {
            "kind": "type_alias",
            "generics": format_generics(ta.get("generics", {})),
            "target": format_type(ta["type"]),
        }
    return None


def extract_rust_profile_from_doc(doc: dict[str, Any]) -> dict[str, Any]:
    index = doc["index"]
    exports: dict[str, Any] = {}
    visited_mods: set[tuple[int, str]] = set()

    def walk_module(mod_id: int, prefix: str) -> None:
        key = (mod_id, prefix)
        if key in visited_mods:
            return
        visited_mods.add(key)
        mod = index[str(mod_id)]
        for item_id in mod["inner"]["module"].get("items", []):
            item = index.get(str(item_id))
            if not item or is_doc_hidden(item):
                continue
            if item.get("visibility") != "public":
                continue
            inner = item["inner"]
            kind = next(iter(inner))
            if kind == "use":
                use = inner["use"]
                target_id = use.get("id")
                if target_id is None:
                    continue
                target = index.get(str(target_id))
                if not target or is_doc_hidden(target):
                    continue
                tkind = next(iter(target["inner"]))
                if use.get("is_glob") and tkind == "module":
                    walk_module(target_id, prefix)
                elif tkind == "module":
                    mod_path = f"{prefix}::{use['name']}"
                    exports[mod_path] = {"kind": "module"}
                    walk_module(target_id, mod_path)
                else:
                    summary = extract_item_summary(target, index)
                    if summary is not None:
                        exports[f"{prefix}::{use['name']}"] = summary
            elif kind == "module":
                mod_path = f"{prefix}::{item['name']}"
                exports[mod_path] = {"kind": "module"}
                walk_module(item_id, mod_path)
            else:
                summary = extract_item_summary(item, index)
                if summary is not None:
                    exports[f"{prefix}::{item['name']}"] = summary

    walk_module(doc["root"], "tachibana")
    return {"exports": dict(sorted(exports.items()))}


def run_cmd(cmd: list[str], cwd: Path = REPO_ROOT, extra_env: dict[str, str] | None = None) -> None:
    env = os.environ.copy()
    env.pop("RUSTUP_TOOLCHAIN", None)
    if extra_env:
        env.update(extra_env)
    res = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"command failed ({res.returncode}): {' '.join(cmd)}\n{res.stdout}\n{res.stderr}")


def extract_rust_api() -> dict[str, Any]:
    profiles: dict[str, Any] = {}
    doc_path = REPO_ROOT / "target" / "doc" / "tachibana.json"
    for name, flags in RUST_PROFILES.items():
        cmd = [
            "cargo",
            "rustdoc",
            "--locked",
            "-p",
            "tachibana",
            "--lib",
            *flags,
            "--",
            "-Z",
            "unstable-options",
            "--output-format",
            "json",
        ]
        run_cmd(cmd, extra_env={"RUSTC_BOOTSTRAP": "1"})
        doc = read_json(doc_path)
        profiles[name] = extract_rust_profile_from_doc(doc)
    return {"schema": "tachibana-rust-api-v2", "profiles": profiles}


# ---------------------------------------------------------------------------
# Wire and diagnostic reason extraction (via compiled Rust contract test)
# ---------------------------------------------------------------------------


def extract_wire_and_reasons() -> dict[str, Any]:
    with tempfile.TemporaryDirectory() as tmp:
        out_path = Path(tmp) / "wire-and-reasons.json"
        run_cmd(
            [
                "cargo",
                "test",
                "--locked",
                "--features",
                "eval,uniffi",
                "--test",
                "it",
                "contract_compatibility::v2_api_baseline_wire_and_reasons",
                "--",
                "--exact",
            ],
            extra_env={"TACHIBANA_WRITE_WIRE_SNAPSHOT": str(out_path)},
        )
        data = read_json(out_path)
    # Also cross-check browser RPC protocol constants from packages/tachibana/src/protocol.ts.
    proto_ts = (REPO_ROOT / "packages" / "tachibana" / "src" / "protocol.ts").read_text(encoding="utf-8")
    rpc_match = re.search(r"export const RPC_PROTOCOL_VERSION\s*=\s*(\d+)", proto_ts)
    host_match = re.search(r"export const HOST_CONTRACT_SCHEMA_VERSION\s*=\s*(\d+)", proto_ts)
    if not rpc_match or not host_match:
        raise RuntimeError("failed to read RPC_PROTOCOL_VERSION / HOST_CONTRACT_SCHEMA_VERSION from protocol.ts")
    data["rpc_protocol_version"] = int(rpc_match.group(1))
    data["browser_host_contract_schema_version"] = int(host_match.group(1))
    return data


# ---------------------------------------------------------------------------
# Generated client declaration extraction (TS/WASM + UniFFI Kotlin/Swift)
# ---------------------------------------------------------------------------


def strip_c_comments(text: str) -> str:
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    text = re.sub(r"//[^\n]*", "", text)
    return text


def norm_ws(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip()


def split_top_level(text: str, sep: str) -> list[str]:
    parts: list[str] = []
    depth_paren = depth_brace = depth_bracket = depth_angle = 0
    in_str: str | None = None
    buf: list[str] = []
    i = 0
    while i < len(text):
        ch = text[i]
        if in_str:
            buf.append(ch)
            if ch == "\\" and i + 1 < len(text):
                i += 1
                buf.append(text[i])
            elif ch == in_str:
                in_str = None
        elif ch in ('"', "'", "`"):
            in_str = ch
            buf.append(ch)
        else:
            if ch == "(":
                depth_paren += 1
            elif ch == ")":
                depth_paren = max(0, depth_paren - 1)
            elif ch == "{":
                depth_brace += 1
            elif ch == "}":
                depth_brace = max(0, depth_brace - 1)
            elif ch == "[":
                depth_bracket += 1
            elif ch == "]":
                depth_bracket = max(0, depth_bracket - 1)
            elif ch == "<":
                depth_angle += 1
            elif ch == ">" and (i == 0 or text[i - 1] != "="):
                depth_angle = max(0, depth_angle - 1)
            if (
                ch == sep
                and depth_paren == 0
                and depth_brace == 0
                and depth_bracket == 0
                and depth_angle == 0
            ):
                part = "".join(buf).strip()
                if part:
                    parts.append(part)
                buf = []
                i += 1
                continue
            buf.append(ch)
        i += 1
    tail = "".join(buf).strip()
    if tail:
        parts.append(tail)
    return parts


def extract_braced_block(text: str, open_idx: int) -> tuple[str, int]:
    assert text[open_idx] == "{"
    depth = 0
    i = open_idx
    in_str: str | None = None
    while i < len(text):
        ch = text[i]
        if in_str:
            if ch == "\\" and i + 1 < len(text):
                i += 2
                continue
            if ch == in_str:
                in_str = None
        elif ch in ('"', "'", "`"):
            in_str = ch
        elif ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return text[open_idx + 1 : i], i + 1
        i += 1
    raise ValueError("unclosed brace block")


def extract_paren_block(text: str, open_idx: int) -> tuple[str, int]:
    assert text[open_idx] == "("
    depth = 0
    i = open_idx
    in_str: str | None = None
    while i < len(text):
        ch = text[i]
        if in_str:
            if ch == "\\" and i + 1 < len(text):
                i += 2
                continue
            if ch == in_str:
                in_str = None
        elif ch in ('"', "'", "`"):
            in_str = ch
        elif ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
            if depth == 0:
                return text[open_idx + 1 : i], i + 1
        i += 1
    raise ValueError("unclosed paren block")


def parse_ts_dts(text: str, *, skip_interfaces: set[str] | None = None) -> dict[str, Any]:
    cleaned = strip_c_comments(text)
    skip_interfaces = skip_interfaces or set()
    types: dict[str, Any] = {}
    interfaces: dict[str, dict[str, Any]] = {}
    classes: dict[str, dict[str, str]] = {}
    functions: dict[str, str] = {}
    constants: dict[str, str] = {}
    reexports: list[str] = []

    i = 0
    n = len(cleaned)
    while i < n:
        m = re.search(
            r"(?m)^export\s+(?:default\s+)?(?:declare\s+)?(?:(type|interface|class|function|const)\b|(\{|\*))",
            cleaned[i:],
        )
        if not m:
            break
        start = i + m.start()
        kw = m.group(1) or m.group(2)
        pos = i + m.end()

        if kw in ("{", "*"):
            semi = cleaned.find(";", start)
            if semi == -1:
                break
            stmt = norm_ws(cleaned[start : semi + 1])
            reexports.append(stmt)
            i = semi + 1
            continue

        if kw == "const":
            semi = cleaned.find(";", pos)
            if semi == -1:
                break
            body = norm_ws(cleaned[pos:semi])
            cm = re.match(r"([A-Za-z0-9_$]+)\s*([:=].*)", body)
            if cm:
                constants[cm.group(1)] = norm_ws(cm.group(2))
            i = semi + 1
            continue

        if kw == "function":
            semi = cleaned.find(";", pos)
            if semi == -1:
                break
            body = norm_ws(cleaned[pos:semi])
            fm = re.match(r"([A-Za-z0-9_$]+)\s*(.*)", body)
            if fm and not fm.group(1).startswith("__wbg_"):
                functions[fm.group(1)] = norm_ws(fm.group(2))
            i = semi + 1
            continue

        if kw == "type":
            # Skip `export type { ... } from ...;` and `export type * from ...;`
            rest = cleaned[pos:].lstrip()
            if rest.startswith("{") or rest.startswith("*"):
                semi = cleaned.find(";", start)
                if semi == -1:
                    break
                reexports.append(norm_ws(cleaned[start : semi + 1]))
                i = semi + 1
                continue
            # Find statement-ending `;` at brace depth 0
            depth = 0
            j = pos
            while j < n:
                ch = cleaned[j]
                if ch == "{":
                    depth += 1
                elif ch == "}":
                    depth = max(0, depth - 1)
                elif ch == ";" and depth == 0:
                    break
                j += 1
            body = norm_ws(cleaned[pos:j])
            tm = re.match(r"([A-Za-z0-9_$]+(?:<[^>]+>)?)\s*=\s*(.*)", body)
            if tm:
                tname = tm.group(1)
                rhs = norm_ws(tm.group(2))
                members = split_top_level(rhs, "|")
                if len(members) > 1:
                    types[tname] = {"union": sorted(norm_ws(x) for x in members)}
                else:
                    types[tname] = {"alias": rhs}
            i = j + 1
            continue

        if kw == "interface":
            brace = cleaned.find("{", pos)
            if brace == -1:
                break
            header = norm_ws(cleaned[pos:brace])
            iname = header.split()[0]
            block, next_i = extract_braced_block(cleaned, brace)
            if iname not in skip_interfaces:
                fields: dict[str, Any] = {}
                for stmt in split_top_level(block, ";"):
                    stmt = norm_ws(stmt)
                    if not stmt:
                        continue
                    fm = re.match(r"(?:readonly\s+)?([A-Za-z0-9_$]+)(\?)?\s*:\s*(.*)", stmt)
                    if fm:
                        fields[fm.group(1)] = {
                            "optional": bool(fm.group(2)),
                            "type": norm_ws(fm.group(3)),
                        }
                    else:
                        # Method signature on interface
                        mm = re.match(r"([A-Za-z0-9_$]+)\s*(\(.*)", stmt)
                        if mm:
                            fields[mm.group(1)] = {"optional": False, "type": norm_ws(mm.group(2))}
                interfaces[iname] = dict(sorted(fields.items()))
            i = next_i
            continue

        if kw == "class":
            brace = cleaned.find("{", pos)
            if brace == -1:
                break
            header = norm_ws(cleaned[pos:brace])
            cname = header.split()[0]
            block, next_i = extract_braced_block(cleaned, brace)
            members: dict[str, str] = {}
            for stmt in split_top_level(block, ";"):
                stmt = norm_ws(stmt)
                if not stmt or stmt.startswith("private ") or stmt.startswith("protected "):
                    continue
                if stmt.startswith("[Symbol."):
                    key, sig = stmt.split("(", 1)
                    members[key.strip()] = "(" + sig
                    continue
                mm = re.match(r"(static\s+|get\s+|readonly\s+)?([A-Za-z0-9_$]+)\s*(.*)", stmt)
                if mm:
                    prefix = (mm.group(1) or "").strip()
                    mname = mm.group(2)
                    key = f"{prefix} {mname}".strip()
                    members[key] = norm_ws(mm.group(3))
            classes[cname] = dict(sorted(members.items()))
            i = next_i
            continue

    return {
        "constants": dict(sorted(constants.items())),
        "reexports": sorted(reexports),
        "types": dict(sorted(types.items())),
        "interfaces": dict(sorted(interfaces.items())),
        "classes": dict(sorted(classes.items())),
        "functions": dict(sorted(functions.items())),
    }


def extract_ts_declarations() -> dict[str, Any]:
    wasm_dts = REPO_ROOT / "packages" / "tachibana" / "wasm" / "tachibana_wasm.d.ts"
    dist_dir = REPO_ROOT / "packages" / "tachibana" / "dist"
    if not wasm_dts.exists():
        raise RuntimeError(
            f"missing {wasm_dts}; run `node packages/tachibana/scripts/build.mjs` first"
        )
    if not (dist_dir / "index.d.ts").exists():
        raise RuntimeError(
            f"missing {dist_dir / 'index.d.ts'}; run `node packages/tachibana/scripts/build.mjs` first"
        )

    wasm_surface = parse_ts_dts(
        wasm_dts.read_text(encoding="utf-8"),
        skip_interfaces={"InitOutput"},
    )

    npm_modules: dict[str, Any] = {}
    for name in ("index.d.ts", "client.d.ts", "error.d.ts", "protocol.d.ts", "types.d.ts", "sudachi-opfs.d.ts", "worker.d.ts"):
        path = dist_dir / name
        if path.exists():
            npm_modules[name] = parse_ts_dts(path.read_text(encoding="utf-8"))

    return {"wasm_ts": wasm_surface, "npm_ts": npm_modules}


def parse_kotlin_fields(param_block: str) -> dict[str, Any]:
    fields: dict[str, Any] = {}
    for raw in split_top_level(param_block, ","):
        stmt = norm_ws(raw)
        if not stmt:
            continue
        m = re.match(r"(?:var|val)\s+`?([A-Za-z0-9_]+)`?\s*:\s*([^=]+?)(?:\s*=\s*(.*))?$", stmt)
        if m:
            fields[m.group(1)] = {
                "type": norm_ws(m.group(2)),
                "default": norm_ws(m.group(3)) if m.group(3) is not None else None,
            }
    return dict(sorted(fields.items()))


def parse_uniffi_kotlin(text: str) -> dict[str, Any]:
    cleaned = strip_c_comments(text)
    data_classes: dict[str, Any] = {}
    enum_classes: dict[str, list[str]] = {}
    sealed_classes: dict[str, dict[str, Any]] = {}

    # Top-level data classes
    for m in re.finditer(r"(?m)^data class\s+([A-Za-z0-9_]+)\s*\(", cleaned):
        name = m.group(1)
        params, _ = extract_paren_block(cleaned, m.end() - 1)
        data_classes[name] = parse_kotlin_fields(params)

    # Top-level enum classes
    for m in re.finditer(r"(?m)^enum class\s+([A-Za-z0-9_]+)\s*\{", cleaned):
        name = m.group(1)
        block, _ = extract_braced_block(cleaned, m.end() - 1)
        head = block.split(";", 1)[0]
        entries = [norm_ws(e).strip("`") for e in split_top_level(head, ",") if norm_ws(e)]
        enum_classes[name] = entries

    # Top-level sealed classes
    for m in re.finditer(r"(?m)^sealed class\s+([A-Za-z0-9_]+)\s*\{", cleaned):
        name = m.group(1)
        block, _ = extract_braced_block(cleaned, m.end() - 1)
        subclasses: dict[str, Any] = {}
        for om in re.finditer(r"\bobject\s+([A-Za-z0-9_]+)\s*:\s*" + re.escape(name) + r"\(\)", block):
            subclasses[om.group(1)] = "object"
        for dm in re.finditer(r"\bdata class\s+([A-Za-z0-9_]+)\s*\(", block):
            params, _ = extract_paren_block(block, dm.end() - 1)
            subclasses[dm.group(1)] = parse_kotlin_fields(params)
        sealed_classes[name] = dict(sorted(subclasses.items()))

    return {
        "data_classes": dict(sorted(data_classes.items())),
        "enum_classes": dict(sorted(enum_classes.items())),
        "sealed_classes": dict(sorted(sealed_classes.items())),
    }


def parse_uniffi_swift(text: str) -> dict[str, Any]:
    cleaned = strip_c_comments(text)
    structs: dict[str, Any] = {}
    enums: dict[str, Any] = {}

    for m in re.finditer(r"(?m)^public struct\s+([A-Za-z0-9_]+)\b[^{]*\{", cleaned):
        name = m.group(1)
        if name.startswith("FfiConverter"):
            continue
        block, _ = extract_braced_block(cleaned, m.end() - 1)
        fields: dict[str, str] = {}
        for fm in re.finditer(r"(?m)^\s*public\s+(?:var|let)\s+`?([A-Za-z0-9_]+)`?\s*:\s*([^\n=]+)", block):
            fields[fm.group(1)] = norm_ws(fm.group(2))
        init_params: dict[str, Any] = {}
        im = re.search(r"\bpublic\s+init\s*\(", block)
        if im:
            params, _ = extract_paren_block(block, im.end() - 1)
            for raw in split_top_level(params, ","):
                stmt = norm_ws(raw)
                pm = re.match(r"`?([A-Za-z0-9_]+)`?\s*:\s*([^=]+?)(?:\s*=\s*(.*))?$", stmt)
                if pm:
                    init_params[pm.group(1)] = {
                        "type": norm_ws(pm.group(2)),
                        "default": norm_ws(pm.group(3)) if pm.group(3) is not None else None,
                    }
        structs[name] = {
            "fields": dict(sorted(fields.items())),
            "init_params": dict(sorted(init_params.items())),
        }

    for m in re.finditer(r"(?m)^public enum\s+([A-Za-z0-9_]+)\b[^{]*\{", cleaned):
        name = m.group(1)
        if name.startswith("FfiConverter") or name == "UniffiInternalError":
            continue
        block, _ = extract_braced_block(cleaned, m.end() - 1)
        cases: dict[str, Any] = {}
        pos = 0
        while pos < len(block):
            cm = re.search(r"(?m)^\s*case\s+`?([A-Za-z0-9_]+)`?", block[pos:])
            if not cm:
                break
            cname = cm.group(1)
            after = pos + cm.end()
            while after < len(block) and block[after] in " \t":
                after += 1
            if after < len(block) and block[after] == "(":
                params, next_pos = extract_paren_block(block, after)
                cparams: dict[str, str] = {}
                for raw in split_top_level(params, ","):
                    stmt = norm_ws(raw)
                    pm = re.match(r"`?([A-Za-z0-9_]+)`?\s*:\s*(.*)", stmt)
                    if pm:
                        cparams[pm.group(1)] = norm_ws(pm.group(2))
                cases[cname] = dict(sorted(cparams.items()))
                pos = next_pos
            else:
                cases[cname] = "unit"
                pos = after
        enums[name] = dict(sorted(cases.items()))

    return {
        "structs": dict(sorted(structs.items())),
        "enums": dict(sorted(enums.items())),
    }


def extract_uniffi_declarations() -> dict[str, Any]:
    bindings_dir = REPO_ROOT / "tests" / "bindings"
    run_cmd(
        [
            "cargo",
            "build",
            "--manifest-path",
            str(bindings_dir / "Cargo.toml"),
            "--locked",
            "--features",
            "bindgen",
            "--bin",
            "bindgen",
            "--lib",
        ]
    )
    target_debug = bindings_dir / "target" / "debug"
    system = platform.system()
    if system == "Darwin":
        lib_name = "libreader_smoke.dylib"
    elif system == "Windows":
        lib_name = "reader_smoke.dll"
    else:
        lib_name = "libreader_smoke.so"
    lib_path = target_debug / lib_name
    bindgen = target_debug / ("bindgen.exe" if system == "Windows" else "bindgen")
    if not lib_path.exists():
        raise RuntimeError(f"expected compiled UniFFI library at {lib_path}")

    with tempfile.TemporaryDirectory() as tmp:
        out_dir = Path(tmp)
        run_cmd(
            [str(bindgen), "generate", "-l", "kotlin", "-l", "swift", "-n", "-o", str(out_dir), str(lib_path)],
            cwd=bindings_dir,
        )
        kt_path = out_dir / "uniffi" / "tachibana" / "tachibana.kt"
        swift_path = out_dir / "tachibana.swift"
        return {
            "uniffi_kotlin": parse_uniffi_kotlin(kt_path.read_text(encoding="utf-8")),
            "uniffi_swift": parse_uniffi_swift(swift_path.read_text(encoding="utf-8")),
        }


# ---------------------------------------------------------------------------
# SemVer compatibility comparators (baseline vs current)
# ---------------------------------------------------------------------------


def compare_rust_api(baseline: dict[str, Any], current: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    b_profiles = baseline.get("profiles", {})
    c_profiles = current.get("profiles", {})

    for prof_name, b_prof in b_profiles.items():
        if prof_name not in c_profiles:
            errors.append(f"[rust:{prof_name}] missing feature profile")
            continue
        b_exports = b_prof.get("exports", {})
        c_exports = c_profiles[prof_name].get("exports", {})
        for path, b_item in b_exports.items():
            if path not in c_exports:
                errors.append(f"[rust:{prof_name}] removed public export `{path}`")
                continue
            c_item = c_exports[path]
            kind = b_item["kind"]
            if c_item.get("kind") != kind:
                errors.append(f"[rust:{prof_name}] `{path}` changed kind: {kind} -> {c_item.get('kind')}")
                continue
            if b_item.get("generics") != c_item.get("generics"):
                errors.append(
                    f"[rust:{prof_name}] `{path}` changed generics: {b_item.get('generics')!r} -> {c_item.get('generics')!r}"
                )

            if kind == "struct":
                if b_item["struct_kind"] != c_item["struct_kind"]:
                    errors.append(
                        f"[rust:{prof_name}] struct `{path}` changed layout: {b_item['struct_kind']} -> {c_item['struct_kind']}"
                    )
                if b_item["non_exhaustive"] != c_item["non_exhaustive"]:
                    errors.append(
                        f"[rust:{prof_name}] struct `{path}` changed #[non_exhaustive]: {b_item['non_exhaustive']} -> {c_item['non_exhaustive']}"
                    )
                if not b_item["has_private_fields"] and c_item["has_private_fields"]:
                    errors.append(f"[rust:{prof_name}] struct `{path}` added private fields")
                for fname, fty in b_item["fields"].items():
                    if fname not in c_item["fields"]:
                        errors.append(f"[rust:{prof_name}] struct `{path}` removed public field `{fname}`")
                    elif c_item["fields"][fname] != fty:
                        errors.append(
                            f"[rust:{prof_name}] struct `{path}` field `{fname}` changed type: {fty} -> {c_item['fields'][fname]}"
                        )
                if not b_item["non_exhaustive"] and not b_item["has_private_fields"]:
                    for fname in c_item["fields"]:
                        if fname not in b_item["fields"]:
                            errors.append(
                                f"[rust:{prof_name}] exhaustive struct `{path}` added field `{fname}`"
                            )
                for mname, msig in b_item["methods"].items():
                    if mname not in c_item["methods"]:
                        errors.append(f"[rust:{prof_name}] struct `{path}` removed method `{mname}`")
                    elif c_item["methods"][mname] != msig:
                        errors.append(
                            f"[rust:{prof_name}] struct `{path}` method `{mname}` changed signature: {msig} -> {c_item['methods'][mname]}"
                        )

            elif kind == "enum":
                if b_item["non_exhaustive"] != c_item["non_exhaustive"]:
                    errors.append(
                        f"[rust:{prof_name}] enum `{path}` changed #[non_exhaustive]: {b_item['non_exhaustive']} -> {c_item['non_exhaustive']}"
                    )
                for vname, vshape in b_item["variants"].items():
                    if vname not in c_item["variants"]:
                        errors.append(f"[rust:{prof_name}] enum `{path}` removed variant `{vname}`")
                    elif c_item["variants"][vname] != vshape:
                        errors.append(
                            f"[rust:{prof_name}] enum `{path}` variant `{vname}` changed shape: {vshape} -> {c_item['variants'][vname]}"
                        )
                if not b_item["non_exhaustive"]:
                    for vname in c_item["variants"]:
                        if vname not in b_item["variants"]:
                            errors.append(
                                f"[rust:{prof_name}] exhaustive enum `{path}` added variant `{vname}`"
                            )
                for mname, msig in b_item["methods"].items():
                    if mname not in c_item["methods"]:
                        errors.append(f"[rust:{prof_name}] enum `{path}` removed method `{mname}`")
                    elif c_item["methods"][mname] != msig:
                        errors.append(
                            f"[rust:{prof_name}] enum `{path}` method `{mname}` changed signature: {msig} -> {c_item['methods'][mname]}"
                        )

            elif kind == "trait":
                if b_item["is_unsafe"] != c_item["is_unsafe"]:
                    errors.append(f"[rust:{prof_name}] trait `{path}` changed unsafety")
                if b_item["is_dyn_compatible"] and not c_item["is_dyn_compatible"]:
                    errors.append(f"[rust:{prof_name}] trait `{path}` lost dyn-compatibility")
                for st in c_item["supertraits"]:
                    if st not in b_item["supertraits"]:
                        errors.append(f"[rust:{prof_name}] trait `{path}` added supertrait `{st}`")
                for st in b_item["supertraits"]:
                    if st not in c_item["supertraits"]:
                        errors.append(f"[rust:{prof_name}] trait `{path}` removed supertrait `{st}`")
                # Baseline required methods may remain required or become default (with exact same signature).
                for mname, msig in b_item["required_methods"].items():
                    if mname in c_item["required_methods"]:
                        if c_item["required_methods"][mname] != msig:
                            errors.append(
                                f"[rust:{prof_name}] trait `{path}` required method `{mname}` changed signature: {msig} -> {c_item['required_methods'][mname]}"
                            )
                    elif mname in c_item["default_methods"]:
                        if c_item["default_methods"][mname] != msig:
                            errors.append(
                                f"[rust:{prof_name}] trait `{path}` method `{mname}` changed signature: {msig} -> {c_item['default_methods'][mname]}"
                            )
                    else:
                        errors.append(f"[rust:{prof_name}] trait `{path}` removed required method `{mname}`")
                # Baseline default methods must stay default with same signature.
                for mname, msig in b_item["default_methods"].items():
                    if mname in c_item["required_methods"]:
                        errors.append(f"[rust:{prof_name}] trait `{path}` default method `{mname}` became required")
                    elif mname not in c_item["default_methods"]:
                        errors.append(f"[rust:{prof_name}] trait `{path}` removed default method `{mname}`")
                    elif c_item["default_methods"][mname] != msig:
                        errors.append(
                            f"[rust:{prof_name}] trait `{path}` default method `{mname}` changed signature: {msig} -> {c_item['default_methods'][mname]}"
                        )
                # Adding a new REQUIRED method to an existing trait is breaking; adding a DEFAULT method is compatible.
                for mname in c_item["required_methods"]:
                    if mname not in b_item["required_methods"] and mname not in b_item["default_methods"]:
                        errors.append(f"[rust:{prof_name}] trait `{path}` added required method `{mname}`")
                for atname, atdef in b_item["associated_types"].items():
                    if atname not in c_item["associated_types"]:
                        errors.append(f"[rust:{prof_name}] trait `{path}` removed associated type `{atname}`")
                    elif c_item["associated_types"][atname] != atdef:
                        errors.append(f"[rust:{prof_name}] trait `{path}` changed associated type `{atname}`")
                for atname, atdef in c_item["associated_types"].items():
                    if atname not in b_item["associated_types"] and atdef.get("default") is None:
                        errors.append(f"[rust:{prof_name}] trait `{path}` added required associated type `{atname}`")
                for acname, acdef in b_item["associated_consts"].items():
                    if acname not in c_item["associated_consts"]:
                        errors.append(f"[rust:{prof_name}] trait `{path}` removed associated const `{acname}`")
                    elif c_item["associated_consts"][acname] != acdef:
                        errors.append(f"[rust:{prof_name}] trait `{path}` changed associated const `{acname}`")
                for acname, acdef in c_item["associated_consts"].items():
                    if acname not in b_item["associated_consts"] and acdef.get("default") is None:
                        errors.append(f"[rust:{prof_name}] trait `{path}` added required associated const `{acname}`")

            elif kind == "function":
                if b_item["signature"] != c_item["signature"]:
                    errors.append(
                        f"[rust:{prof_name}] fn `{path}` changed signature: {b_item['signature']} -> {c_item['signature']}"
                    )

            elif kind == "constant":
                if b_item["type"] != c_item["type"] or b_item["value"] != c_item["value"]:
                    errors.append(
                        f"[rust:{prof_name}] const `{path}` changed: {b_item['type']}={b_item['value']} -> {c_item['type']}={c_item['value']}"
                    )

            elif kind == "type_alias":
                if b_item["target"] != c_item["target"]:
                    errors.append(
                        f"[rust:{prof_name}] type `{path}` changed target: {b_item['target']} -> {c_item['target']}"
                    )

    return errors


def compare_defaults_subset(prefix: str, baseline: Any, current: Any, errors: list[str]) -> None:
    if isinstance(baseline, dict):
        if not isinstance(current, dict):
            errors.append(f"[wire] `{prefix}` changed from object to {type(current).__name__}")
            return
        for key, bval in baseline.items():
            if key not in current:
                errors.append(f"[wire] `{prefix}.{key}` removed from default payload")
            else:
                compare_defaults_subset(f"{prefix}.{key}", bval, current[key], errors)
    elif baseline != current:
        errors.append(f"[wire] default `{prefix}` changed: {baseline!r} -> {current!r}")


def compare_wire_and_reasons(baseline: dict[str, Any], current: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    for key in ("contract_schema_version", "rpc_protocol_version", "browser_host_contract_schema_version"):
        if baseline.get(key) != current.get(key):
            errors.append(f"[wire] `{key}` changed: {baseline.get(key)!r} -> {current.get(key)!r}")

    c_stages = set(current.get("diagnostic_stages", []))
    for stage in baseline.get("diagnostic_stages", []):
        if stage not in c_stages:
            errors.append(f"[wire] removed diagnostic Stage `{stage}`")

    c_reasons = set(current.get("diagnostic_reason_codes", []))
    for code in baseline.get("diagnostic_reason_codes", []):
        if code not in c_reasons:
            errors.append(f"[wire] removed or renamed diagnostic reason code `{code}`")

    c_wire_codes = current.get("wire_codes", {})
    for enum_name, b_codes in baseline.get("wire_codes", {}).items():
        if enum_name not in c_wire_codes:
            errors.append(f"[wire] removed wire code enum `{enum_name}`")
            continue
        c_set = set(c_wire_codes[enum_name])
        b_set = set(b_codes)
        for code in b_codes:
            if code not in c_set:
                errors.append(f"[wire] `{enum_name}` removed or renamed wire code `{code}`")
        if enum_name in EXHAUSTIVE_WIRE_ENUMS:
            for code in c_wire_codes[enum_name]:
                if code not in b_set:
                    errors.append(f"[wire] exhaustive `{enum_name}` added wire code `{code}`")

    c_defaults = current.get("wire_defaults", {})
    for dto_name, b_val in baseline.get("wire_defaults", {}).items():
        if dto_name not in c_defaults:
            errors.append(f"[wire] removed wire default DTO `{dto_name}`")
        else:
            compare_defaults_subset(dto_name, b_val, c_defaults[dto_name], errors)

    c_presets = current.get("option_presets_v2", {})
    for preset_name, b_val in baseline.get("option_presets_v2", {}).items():
        if preset_name not in c_presets:
            errors.append(f"[wire] removed v2 option preset `{preset_name}`")
        else:
            compare_defaults_subset(f"preset.{preset_name}", b_val, c_presets[preset_name], errors)

    c_uniffi = current.get("uniffi_defaults", {})
    for field_key, b_default in baseline.get("uniffi_defaults", {}).items():
        if field_key not in c_uniffi:
            errors.append(f"[wire] removed UniFFI default `{field_key}`")
        elif c_uniffi[field_key] != b_default:
            errors.append(
                f"[wire] UniFFI default `{field_key}` changed: {b_default!r} -> {c_uniffi[field_key]!r}"
            )

    return errors


def compare_ts_surface(label: str, baseline: dict[str, Any], current: dict[str, Any], errors: list[str]) -> None:
    for cname, cval in baseline.get("constants", {}).items():
        if cname not in current.get("constants", {}):
            errors.append(f"[{label}] removed constant `{cname}`")
        elif current["constants"][cname] != cval:
            errors.append(f"[{label}] constant `{cname}` changed: {cval} -> {current['constants'][cname]}")

    c_reexports = set(current.get("reexports", []))
    for stmt in baseline.get("reexports", []):
        if stmt not in c_reexports:
            errors.append(f"[{label}] removed or changed re-export `{stmt}`")

    for tname, tdef in baseline.get("types", {}).items():
        if tname not in current.get("types", {}):
            errors.append(f"[{label}] removed type `{tname}`")
            continue
        cdef = current["types"][tname]
        if "union" in tdef and "union" in cdef:
            c_members = set(cdef["union"])
            for member in tdef["union"]:
                if member not in c_members:
                    errors.append(f"[{label}] type `{tname}` removed union member `{member}`")
        elif tdef != cdef:
            errors.append(f"[{label}] type `{tname}` changed: {tdef} -> {cdef}")

    for iname, ifields in baseline.get("interfaces", {}).items():
        if iname not in current.get("interfaces", {}):
            errors.append(f"[{label}] removed interface `{iname}`")
            continue
        cfields = current["interfaces"][iname]
        for fname, fmeta in ifields.items():
            if fname not in cfields:
                errors.append(f"[{label}] interface `{iname}` removed field `{fname}`")
                continue
            cf = cfields[fname]
            if cf["type"] != fmeta["type"]:
                errors.append(f"[{label}] interface `{iname}.{fname}` changed type: {fmeta['type']} -> {cf['type']}")
            if fmeta["optional"] and not cf["optional"]:
                errors.append(f"[{label}] interface `{iname}.{fname}` became required")
        for fname, cf in cfields.items():
            if fname not in ifields and not cf["optional"]:
                errors.append(f"[{label}] interface `{iname}` added required field `{fname}`")

    for cname, cmembers in baseline.get("classes", {}).items():
        if cname not in current.get("classes", {}):
            errors.append(f"[{label}] removed class `{cname}`")
            continue
        cur_members = current["classes"][cname]
        for mname, msig in cmembers.items():
            if mname not in cur_members:
                errors.append(f"[{label}] class `{cname}` removed member `{mname}`")
            elif cur_members[mname] != msig:
                errors.append(f"[{label}] class `{cname}.{mname}` changed signature: {msig} -> {cur_members[mname]}")

    for fname, fsig in baseline.get("functions", {}).items():
        if fname not in current.get("functions", {}):
            errors.append(f"[{label}] removed function `{fname}`")
        elif current["functions"][fname] != fsig:
            errors.append(f"[{label}] function `{fname}` changed signature: {fsig} -> {current['functions'][fname]}")


def compare_uniffi_kotlin(baseline: dict[str, Any], current: dict[str, Any], errors: list[str]) -> None:
    for cname, fields in baseline.get("data_classes", {}).items():
        if cname not in current.get("data_classes", {}):
            errors.append(f"[uniffi_kotlin] removed data class `{cname}`")
            continue
        cfields = current["data_classes"][cname]
        for fname, fmeta in fields.items():
            if fname not in cfields:
                errors.append(f"[uniffi_kotlin] `{cname}` removed field `{fname}`")
            elif cfields[fname] != fmeta:
                errors.append(f"[uniffi_kotlin] `{cname}.{fname}` changed: {fmeta} -> {cfields[fname]}")
        for fname, cf in cfields.items():
            if fname not in fields and cf.get("default") is None:
                errors.append(f"[uniffi_kotlin] `{cname}` added required field `{fname}` without default")

    for ename, entries in baseline.get("enum_classes", {}).items():
        if ename not in current.get("enum_classes", {}):
            errors.append(f"[uniffi_kotlin] removed enum class `{ename}`")
            continue
        c_entries = set(current["enum_classes"][ename])
        for entry in entries:
            if entry not in c_entries:
                errors.append(f"[uniffi_kotlin] `{ename}` removed entry `{entry}`")

    for sname, subs in baseline.get("sealed_classes", {}).items():
        if sname not in current.get("sealed_classes", {}):
            errors.append(f"[uniffi_kotlin] removed sealed class `{sname}`")
            continue
        csubs = current["sealed_classes"][sname]
        for sub_name, sub_def in subs.items():
            if sub_name not in csubs:
                errors.append(f"[uniffi_kotlin] `{sname}` removed subclass `{sub_name}`")
            elif csubs[sub_name] != sub_def:
                errors.append(f"[uniffi_kotlin] `{sname}.{sub_name}` changed: {sub_def} -> {csubs[sub_name]}")


def compare_uniffi_swift(baseline: dict[str, Any], current: dict[str, Any], errors: list[str]) -> None:
    for sname, sdef in baseline.get("structs", {}).items():
        if sname not in current.get("structs", {}):
            errors.append(f"[uniffi_swift] removed struct `{sname}`")
            continue
        csdef = current["structs"][sname]
        for fname, fty in sdef["fields"].items():
            if fname not in csdef["fields"]:
                errors.append(f"[uniffi_swift] `{sname}` removed field `{fname}`")
            elif csdef["fields"][fname] != fty:
                errors.append(f"[uniffi_swift] `{sname}.{fname}` changed type: {fty} -> {csdef['fields'][fname]}")
        for pname, pmeta in sdef["init_params"].items():
            if pname not in csdef["init_params"]:
                errors.append(f"[uniffi_swift] `{sname}.init` removed parameter `{pname}`")
            elif csdef["init_params"][pname] != pmeta:
                errors.append(f"[uniffi_swift] `{sname}.init({pname})` changed: {pmeta} -> {csdef['init_params'][pname]}")
        for pname, cp in csdef["init_params"].items():
            if pname not in sdef["init_params"] and cp.get("default") is None:
                errors.append(f"[uniffi_swift] `{sname}.init` added required parameter `{pname}` without default")

    for ename, cases in baseline.get("enums", {}).items():
        if ename not in current.get("enums", {}):
            errors.append(f"[uniffi_swift] removed enum `{ename}`")
            continue
        ccases = current["enums"][ename]
        for cname, cdef in cases.items():
            if cname not in ccases:
                errors.append(f"[uniffi_swift] `{ename}` removed case `{cname}`")
            elif ccases[cname] != cdef:
                errors.append(f"[uniffi_swift] `{ename}.{cname}` changed: {cdef} -> {ccases[cname]}")


def compare_client_declarations(baseline: dict[str, Any], current: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    if "wasm_ts" in current:
        if "wasm_ts" not in baseline:
            errors.append("[client] baseline missing `wasm_ts`")
        else:
            compare_ts_surface("wasm_ts", baseline["wasm_ts"], current["wasm_ts"], errors)
    if "npm_ts" in current:
        if "npm_ts" not in baseline:
            errors.append("[client] baseline missing `npm_ts`")
        else:
            for mod_name, b_mod in baseline["npm_ts"].items():
                if mod_name not in current["npm_ts"]:
                    errors.append(f"[npm_ts] removed declaration file `{mod_name}`")
                else:
                    compare_ts_surface(f"npm_ts:{mod_name}", b_mod, current["npm_ts"][mod_name], errors)
    if "uniffi_kotlin" in current:
        if "uniffi_kotlin" not in baseline:
            errors.append("[client] baseline missing `uniffi_kotlin`")
        else:
            compare_uniffi_kotlin(baseline["uniffi_kotlin"], current["uniffi_kotlin"], errors)
    if "uniffi_swift" in current:
        if "uniffi_swift" not in baseline:
            errors.append("[client] baseline missing `uniffi_swift`")
        else:
            compare_uniffi_swift(baseline["uniffi_swift"], current["uniffi_swift"], errors)
    return errors


def compare_directories(baseline_dir: Path, current_dir: Path) -> list[str]:
    errors: list[str] = []
    for fname, fn in (
        ("rust-api.json", compare_rust_api),
        ("wire-and-reasons.json", compare_wire_and_reasons),
        ("client-declarations.json", compare_client_declarations),
    ):
        bpath = baseline_dir / fname
        cpath = current_dir / fname
        if bpath.exists():
            if not cpath.exists():
                errors.append(f"missing current snapshot `{fname}`")
            else:
                errors.extend(fn(read_json(bpath), read_json(cpath)))
    return errors


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def select_surfaces(args: argparse.Namespace) -> tuple[bool, bool, bool, bool]:
    if args.all or not (args.rust or args.wire or args.ts or args.uniffi):
        return True, True, True, True
    return args.rust, args.wire, args.ts, args.uniffi


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    for name in ("check", "update"):
        sp = sub.add_parser(name)
        sp.add_argument("--rust", action="store_true", help="Rust exports, traits, and extensible enums by feature")
        sp.add_argument("--wire", action="store_true", help="Wire codes, defaults, and diagnostic reason codes")
        sp.add_argument("--ts", action="store_true", help="Generated WASM and @ilyankin/tachibana TypeScript declarations")
        sp.add_argument("--uniffi", action="store_true", help="Generated UniFFI Kotlin and Swift declarations")
        sp.add_argument("--all", action="store_true", help="All surfaces (default when no flag is given)")
        sp.add_argument("--baseline", type=Path, default=DEFAULT_BASELINE_DIR)

    cmp_p = sub.add_parser("compare", help="Compare two baseline snapshot directories")
    cmp_p.add_argument("baseline_dir", type=Path)
    cmp_p.add_argument("current_dir", type=Path)

    args = parser.parse_args(argv)

    if args.command == "compare":
        errors = compare_directories(args.baseline_dir, args.current_dir)
        if errors:
            for err in errors:
                print(f"BREAKING: {err}", file=sys.stderr)
            return 1
        return 0

    do_rust, do_wire, do_ts, do_uniffi = select_surfaces(args)
    baseline_dir: Path = args.baseline

    if args.command == "update":
        baseline_dir.mkdir(parents=True, exist_ok=True)
        if do_rust:
            write_json(baseline_dir / "rust-api.json", extract_rust_api())
        if do_wire:
            write_json(baseline_dir / "wire-and-reasons.json", extract_wire_and_reasons())
        if do_ts or do_uniffi:
            client_path = baseline_dir / "client-declarations.json"
            client_data = read_json(client_path) if client_path.exists() else {"schema": "tachibana-client-declarations-v2"}
            if do_ts:
                client_data.update(extract_ts_declarations())
            if do_uniffi:
                client_data.update(extract_uniffi_declarations())
            write_json(client_path, client_data)
        print(f"Updated API baseline in {baseline_dir}. Review every change explicitly in git diff.")
        return 0

    # `check` mode
    errors: list[str] = []
    if do_rust:
        errors.extend(compare_rust_api(read_json(baseline_dir / "rust-api.json"), extract_rust_api()))
    if do_wire:
        errors.extend(
            compare_wire_and_reasons(read_json(baseline_dir / "wire-and-reasons.json"), extract_wire_and_reasons())
        )
    if do_ts or do_uniffi:
        client_baseline = read_json(baseline_dir / "client-declarations.json")
        client_current: dict[str, Any] = {"schema": "tachibana-client-declarations-v2"}
        if do_ts:
            client_current.update(extract_ts_declarations())
        if do_uniffi:
            client_current.update(extract_uniffi_declarations())
        errors.extend(compare_client_declarations(client_baseline, client_current))

    if errors:
        for err in errors:
            print(f"BREAKING: {err}", file=sys.stderr)
        return 1

    checked = [label for label, flag in (("rust", do_rust), ("wire", do_wire), ("ts", do_ts), ("uniffi", do_uniffi)) if flag]
    print(f"API baseline check passed ({', '.join(checked)}) against {baseline_dir}.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
