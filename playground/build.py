"""Build a self-contained Pages directory using the published browser distribution."""
import json
import sys
from pathlib import Path
import shutil
from zipfile import ZipFile, ZipInfo

package = Path("node_modules/@ilyankin/tachibana")
out = Path(".test-pages/tachibana" if "--test" in sys.argv else "dist")
if out.exists():
    shutil.rmtree(out)
shutil.copytree("site", out)
for name in ["dist", "wasm", "licenses"]:
    shutil.copytree(package / name, out / "engine" / name, ignore=shutil.ignore_patterns("*.map", "*.d.ts"))
for name in ["LICENSE-MIT", "LICENSE-APACHE", "THIRD_PARTY_NOTICES.md"]:
    shutil.copy(package / name, out / "engine")

rows = []
for index, line in enumerate(Path("terms.tsv").read_text(encoding="utf8").splitlines(), 1):
    word, reading, rule, meaning = line.split("\t")
    rows.append([word, reading, None, rule, 0, [meaning], index, ""])
with ZipFile(out / "sample.zip", "w") as archive:
    archive.writestr(ZipInfo("index.json"), json.dumps({"title": "Sample dictionary", "revision": "1", "format": 3}))
    archive.writestr(ZipInfo("term_bank_1.json"), json.dumps(rows, ensure_ascii=False))
