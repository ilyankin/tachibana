#!/usr/bin/env python3
"""Compare two private eval-words snapshots. Emit JSON Lines locally, one changed field per line."""

import argparse
import hashlib
import json
from pathlib import Path
import sys


def record(stream, number):
    line = stream.readline()
    digest, tab, body = line.removesuffix(b"\n").partition(b"\t")
    if not tab or not line.endswith(b"\n") or hashlib.sha256(body).hexdigest().encode() != digest:
        raise ValueError(f"{stream.name}:{number}: missing or damaged record")
    value = json.loads(body)
    if not isinstance(value, dict):
        raise ValueError(f"{stream.name}:{number}: expected an object")
    return digest, value


def tap_key(row, profiles, number, reader_field):
    profile, case, position = row.get("profile"), row.get("case"), row.get("byte")
    if (not isinstance(profile, str) or profile not in profiles or not isinstance(case, str)
            or type(position) is not int or position < 0):
        raise ValueError(f"line {number}: invalid tap identity")
    for stage, field in (("direct", "hits"), ("grouped", "words"), ("reader", reader_field)):
        if not isinstance(row.get(stage), dict) or not isinstance(row[stage].get(field), list):
            raise ValueError(f"line {number}: missing {stage}.{field}")
    return dict(profile=profile, case=case, byte=position)


MISSING = object()


def differences(left, right, path=""):
    if isinstance(left, dict) and isinstance(right, dict):
        for key in sorted(left.keys() | right.keys()):
            yield from differences(left.get(key, MISSING), right.get(key, MISSING),
                                   f"{path}.{key}" if path else key)
    elif isinstance(left, list) and isinstance(right, list):
        for i in range(max(len(left), len(right))):
            yield from differences(left[i] if i < len(left) else MISSING,
                                   right[i] if i < len(right) else MISSING, f"{path}[{i}]")
    elif type(left) is not type(right) or left != right:
        change = {"path": path}
        if left is not MISSING:
            change["before"] = left
        if right is not MISSING:
            change["after"] = right
        yield change


def compare(before, after):
    digest, header = record(before, 1)
    if digest != record(after, 1)[0]:
        raise ValueError("incompatible manifests: check schema, dataset, dictionaries, frequency, profiles and options")
    taps, profiles = header.get("taps"), header.get("profiles")
    schema = header.get("schema")
    if schema == "reader-parity-v2":
        reader_field = "words"
    elif schema == "reader-parity-v1":
        reader_field = "cards"
    else:
        raise ValueError("unsupported reader parity schema")
    if (type(taps) is not int or taps <= 0
            or not isinstance(profiles, dict) or not profiles
            or not {"dataset", "dictionaries", "options", "frequency", "excluded_ids"} <= header.keys()):
        raise ValueError(f"invalid {schema} manifest")
    for number in range(2, taps + 2):
        old_hash, old = record(before, number)
        new_hash, new = record(after, number)
        key = tap_key(old, profiles, number, reader_field)
        if old_hash == new_hash:
            continue
        if key != tap_key(new, profiles, number, reader_field):
            raise ValueError(f"line {number}: tap identities or order differ")
        found = False
        for change in differences(old, new):
            found = True
            yield {**key, **change}
        if not found:
            raise ValueError(f"line {number}: different serialization of equivalent values")
    if before.read(1) or after.read(1):
        raise ValueError("more records than declared")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    args = parser.parse_args()
    status = 0
    try:
        with args.before.open("rb") as before, args.after.open("rb") as after:
            for diff in compare(before, after):
                print(json.dumps(diff, ensure_ascii=False))
                status = 1
    except (ValueError, OSError) as error:
        parser.error(str(error))
    return status


if __name__ == "__main__":
    sys.exit(main())
