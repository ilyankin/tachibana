"""Validate the mobile Maven repository, sign a Central Portal ZIP, and optionally upload it."""
import argparse
import base64
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
import xml.etree.ElementTree as ET
from zipfile import ZipFile, ZIP_DEFLATED

CENTRAL_API = "https://central.sonatype.com/api/v1/publisher"
PUBLISHING_TYPES = ("USER_MANAGED", "AUTOMATIC")

sdk = Path(__file__).resolve().parent.parent / "kmp"
properties = dict(line.split("=", 1) for line in (sdk / "gradle.properties").read_text().splitlines() if "=" in line)
version = properties["VERSION_NAME"]
group = properties["GROUP"]
repo = sdk / "build/bridge-repo"
root = repo.joinpath(*group.split("."))
hashes = ("md5", "sha1", "sha256", "sha512")
abis = {"arm64-v8a", "armeabi-v7a", "x86_64"}


def check_archive(path, data):
    with ZipFile(io.BytesIO(data)) as archive:
        infos = archive.infolist()
        by_offset = sorted(infos, key=lambda info: info.header_offset)
        for current, following in zip(by_offset, by_offset[1:]):
            if current.header_offset + 30 + current.compress_size > following.header_offset:
                raise ValueError(f"Overlapping entry in {path}: {current.filename}")
        seen = set()
        for info in infos:
            name = info.filename
            if name in seen:
                raise ValueError(f"Duplicate entry in {path}: {name}")
            seen.add(name)
            parts = Path(name.lower()).parts
            if any(part.endswith((".dic", ".zip", ".db", ".sqlite", ".sqlite3", ".dsym", ".p12", ".key"))
                   or part.endswith(("-wal", "-shm", "-journal")) for part in parts):
                raise ValueError(f"Unexpected payload in {path}: {name}")
            content = archive.read(info)
            # Class file 61 is Java 17, the oldest JDK of current Android builds. A newer one comes from the JDK of the
            # build machine, and an app on JDK 17 cannot compile against it.
            if name.endswith(".class") and int.from_bytes(content[6:8], "big") > 61:
                raise ValueError(f"Class newer than Java 17 in {path}: {name}")
            if name.endswith(".jar"):
                check_archive(Path(name), content)
            if b"/Users/" in content or b"/home/" in content:
                raise ValueError(f"Local path in {path}: {name}")
            if name.endswith(".so"):
                # Our library keeps its symbol table and build ID: a consumer's build strips the packaged copy and
                # saves the names for native stack traces. DWARF and other libraries' tables stay out.
                ours = name.endswith("/libtachibana_ffi.so")
                if b".debug_info\0" in content or (not ours and b".symtab\0" in content):
                    raise ValueError(f"Unstripped library in {path}: {name}")
                if ours and (b".symtab\0" not in content or b".note.gnu.build-id\0" not in content):
                    raise ValueError(f"No symbol table or build ID in {path}: {name}")
        if path.name.endswith("-javadoc.jar"):
            archive.getinfo("index.html")
        if path.name.startswith("tachibana-bindings-android") and path.suffix == ".aar":
            for abi in abis:
                archive.getinfo(f"jni/{abi}/libtachibana_ffi.so")
            archive.getinfo("proguard.txt")
        if "-cinterop-" in path.name and path.suffix == ".klib":
            if not any(n.endswith("/included/libtachibana_ffi.a") for n in archive.namelist()):
                raise ValueError(f"No native archive in {path}")


def verify(name, suffix):
    base = root / name / version
    stem = f"{name}-{version}"
    pom = base / f"{stem}.pom"
    metadata = base / f"{stem}.module"
    project = ET.parse(pom)
    for field, value in (("groupId", group), ("artifactId", name), ("version", version)):
        if project.findtext("{*}" + field) != value:
            raise ValueError(f"Incorrect {field} in {pom}")
    for field in ("name", "description", "url", "licenses/license/name", "licenses/license/url",
                  "developers/developer/name", "scm/url", "scm/connection", "scm/developerConnection"):
        if not project.findtext("/".join("{*}" + key for key in field.split("/"))):
            raise ValueError(f"Missing {field} in {pom}")
    if name == "tachibana-kmp-android":
        deps = {d.findtext("{*}artifactId"): d.findtext("{*}scope")
                for d in project.findall("{*}dependencies/{*}dependency")}
        for dep in ("tachibana-bindings-android", "kotlinx-coroutines-core-jvm"):
            if deps.get(dep) != "compile":
                raise ValueError(f"Missing compile dependency {dep}")

    files = {pom, metadata, base / f"{stem}-sources.jar", base / f"{stem}-javadoc.jar"}
    if not suffix:
        files.add(base / f"{stem}-kotlin-tooling-metadata.json")
    variants = json.loads(metadata.read_text())["variants"]
    if not suffix:
        expected = {name + tail for tail in ("-android", "-iosarm64", "-iossimulatorarm64")}
        published = {v["available-at"]["module"] for v in variants if "available-at" in v}
        if published != expected:
            raise ValueError(f"Unexpected mobile targets for {name}: {published}")
    for variant in variants:
        if "available-at" in variant:
            target = (base / variant["available-at"]["url"]).resolve()
            if not target.is_relative_to(root.resolve()) or not target.is_file():
                raise FileNotFoundError(target)
        for item in variant.get("files", []):
            path = base / item["url"]
            if item["url"] != path.name or path.resolve().parent != base.resolve() or not path.name.startswith(stem):
                raise ValueError(f"Unexpected artifact {path}")
            if hashlib.sha256(path.read_bytes()).hexdigest() != item["sha256"]:
                raise ValueError(f"Gradle metadata mismatch for {path}")
            files.add(path)
    extension = {"": "jar", "-android": "aar"}.get(suffix, "klib")
    if base / f"{stem}.{extension}" not in files:
        raise ValueError(f"No main artifact for {name}")
    for path in sorted(files):
        data = path.read_bytes()
        if path.suffix in (".jar", ".aar", ".klib"):
            check_archive(path, data)
        elif any(local in data for local in (b"file:/", b"/Users/", b"/home/")):
            raise ValueError(f"Local path in {path}")
        for algorithm in hashes:
            checksum = Path(f"{path}.{algorithm}")
            if checksum.read_text().strip() != hashlib.new(algorithm, data).hexdigest():
                raise ValueError(f"Incorrect checksum {checksum}")
    print(name, len(variants), "variants")
    return files


def bundle(files, output):
    # Sign only files referenced by the current build. Never glob a reused Maven repository.
    fingerprint = os.environ["SIGNING_FINGERPRINT"]
    if not re.fullmatch(r"[A-Fa-f0-9]{40}(?:[A-Fa-f0-9]{24})?", fingerprint):
        raise ValueError("Expected a full OpenPGP fingerprint")
    temp = output.with_suffix(".tmp")
    with ZipFile(temp, "w", compression=ZIP_DEFLATED) as archive:
        for path in sorted(files):
            name = path.relative_to(repo).as_posix()
            command = ["gpg", "--batch", "--armor", "--detach-sign", "--local-user", fingerprint]
            if "SIGNING_PASSWORD" in os.environ:
                command += ["--pinentry-mode", "loopback", "--passphrase-fd", "0"]
            signature = subprocess.run(command + ["--output", "-", str(path)], check=True,
                                       input=os.environ.get("SIGNING_PASSWORD", "").encode(),
                                       stdout=subprocess.PIPE).stdout
            subprocess.run(["gpg", "--batch", "--verify", "-", str(path)], input=signature,
                           check=True, stderr=subprocess.PIPE)
            archive.write(path, name)
            archive.writestr(name + ".asc", signature)
            for algorithm in hashes:
                archive.write(f"{path}.{algorithm}", f"{name}.{algorithm}")
    temp.replace(output)
    print(f"Verified {len(files)} signatures in {output}")


def upload_bundle(bundle_path, deployment_name, publishing_type="USER_MANAGED",
                  api_base=CENTRAL_API, timeout_seconds=900, poll_interval=15):
    if publishing_type not in PUBLISHING_TYPES:
        raise ValueError(f"Unsupported publishing type: {publishing_type}")
    username = os.environ.get("CENTRAL_USERNAME", "").strip()
    password = os.environ.get("CENTRAL_PASSWORD", "").strip()
    if not username or not password:
        raise ValueError("CENTRAL_USERNAME and CENTRAL_PASSWORD must be set")
    token = base64.b64encode(f"{username}:{password}".encode("utf-8")).decode("ascii")
    auth_header = f"Bearer {token}"

    boundary = uuid.uuid4().hex
    body = (
        f"--{boundary}\r\n"
        f'Content-Disposition: form-data; name="bundle"; filename="{bundle_path.name}"\r\n'
        "Content-Type: application/octet-stream\r\n\r\n"
    ).encode("utf-8") + bundle_path.read_bytes() + f"\r\n--{boundary}--\r\n".encode("utf-8")

    query = urllib.parse.urlencode({"name": deployment_name, "publishingType": publishing_type})
    upload_req = urllib.request.Request(
        f"{api_base}/upload?{query}",
        data=body,
        headers={
            "Authorization": auth_header,
            "Content-Type": f"multipart/form-data; boundary={boundary}",
        },
        method="POST",
    )
    try:
        with urllib.request.urlopen(upload_req, timeout=300) as resp:
            if resp.status not in (200, 201):
                raise RuntimeError(f"Unexpected upload status: HTTP {resp.status}")
            deployment_id = resp.read().decode("utf-8").strip().strip('"')
    except urllib.error.HTTPError as err:
        detail = err.read().decode("utf-8", errors="replace").strip()
        raise RuntimeError(f"Central Portal upload failed (HTTP {err.code}): {detail}") from None

    if not deployment_id:
        raise RuntimeError("Central Portal upload returned an empty deployment ID")
    print(f"Uploaded {bundle_path.name} as deployment {deployment_id} ({publishing_type})", flush=True)

    target_states = {"VALIDATED", "PUBLISHING", "PUBLISHED"} if publishing_type == "USER_MANAGED" else {"PUBLISHED"}
    status_url = f"{api_base}/status?{urllib.parse.urlencode({'id': deployment_id})}"
    deadline = time.monotonic() + timeout_seconds
    last_state = None
    transient_errors = 0

    while True:
        status_req = urllib.request.Request(
            status_url,
            data=b"",
            headers={"Authorization": auth_header, "Accept": "application/json"},
            method="POST",
        )
        try:
            with urllib.request.urlopen(status_req, timeout=30) as resp:
                payload = json.loads(resp.read().decode("utf-8"))
            transient_errors = 0
        except urllib.error.HTTPError as err:
            detail = err.read().decode("utf-8", errors="replace").strip()
            if 500 <= err.code < 600 and transient_errors < 5:
                transient_errors += 1
                print(f"Transient HTTP {err.code} checking status (attempt {transient_errors}/5)", flush=True)
            else:
                raise RuntimeError(f"Central Portal status check failed (HTTP {err.code}): {detail}") from None
        except urllib.error.URLError as err:
            if transient_errors < 5:
                transient_errors += 1
                print(f"Transient network error checking status (attempt {transient_errors}/5): {err.reason}", flush=True)
            else:
                raise RuntimeError(f"Central Portal status check failed: {err.reason}") from None
        else:
            state = payload.get("deploymentState") or payload.get("deploymentStatus")
            if state != last_state:
                print(f"Deployment {deployment_id}: {state}", flush=True)
                last_state = state
            if state in target_states:
                for purl in payload.get("purls") or ():
                    print(f"  {purl}", flush=True)
                print("Review in Central Portal: https://central.sonatype.com/publishing/deployments", flush=True)
                return deployment_id
            if state == "FAILED":
                errors = json.dumps(payload.get("errors") or payload, indent=2, ensure_ascii=False)
                raise RuntimeError(f"Central Portal validation failed for deployment {deployment_id}:\n{errors}")

        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError(
                f"Timed out waiting for deployment {deployment_id} (last state: {last_state}). "
                "Check https://central.sonatype.com/publishing/deployments"
            )
        time.sleep(min(poll_interval, remaining))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", action="store_true")
    parser.add_argument("--upload", action="store_true")
    parser.add_argument("--publishing-type", choices=PUBLISHING_TYPES, default="USER_MANAGED")
    args = parser.parse_args()
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Expected a stable VERSION_NAME")
    bundle_path = sdk / f"build/central-{version}.zip"
    if args.bundle or not args.upload:
        artifacts = set()
        for module in ("tachibana-kmp", "tachibana-bindings"):
            for suffix in ("", "-android", "-iosarm64", "-iossimulatorarm64"):
                artifacts.update(verify(module + suffix, suffix))
        if args.bundle:
            bundle(artifacts, bundle_path)
    if args.upload:
        if not bundle_path.is_file():
            raise FileNotFoundError(bundle_path)
        upload_bundle(bundle_path, f"{group}:tachibana-kmp:{version}", args.publishing_type)
