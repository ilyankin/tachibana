"""Check all advertised mobile variants before testing Android consumption."""
import json
from pathlib import Path
import xml.etree.ElementTree as ET

root = Path(__file__).resolve().parent.parent / "kmp/build/bridge-repo/io/github/ilyankin"
for module in ("tachibana-kmp", "tachibana-bindings"):
    for suffix in ("", "-android", "-iosarm64", "-iossimulatorarm64"):
        name = module + suffix
        base = root / name / "2.0.0"
        text = (base / f"{name}-2.0.0.module").read_text()
        pom = (base / f"{name}-2.0.0.pom").read_text()
        if any(local in text + pom for local in ("file:/", "/Users/", "/home/")):
            raise ValueError(f"Local path in {name}")
        variants = json.loads(text)["variants"]
        for variant in variants:
            entries = variant.get("files", [])
            if "available-at" in variant:
                entries = [variant["available-at"]]
            for entry in entries:
                path = (base / entry["url"]).resolve()
                if not path.is_relative_to(root.resolve()) or not path.is_file():
                    raise FileNotFoundError(path)
        if name == "tachibana-kmp-android":
            dependencies = {
                item.findtext("{*}artifactId"): item.findtext("{*}scope")
                for item in ET.fromstring(pom).findall("{*}dependencies/{*}dependency")
            }
            for dep in ("tachibana-bindings-android", "kotlinx-coroutines-core-jvm"):
                if dependencies.get(dep) != "compile":
                    raise ValueError(f"Missing compile dependency {dep}")
        print(name, len(variants), "variants")
