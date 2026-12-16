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


def structured(tag, kind, content, **attributes):
    return {"tag": tag, "data": {"content": kind}, "content": content, **attributes}


def glossary(meanings, example):
    items = [{"tag": "li", "content": meaning} for meaning in meanings.split("|")]
    content = [structured("ol", "senses", items)]
    if example:
        japanese, english = example
        content.append(structured("div", "example-sentence", [
            structured("div", "example-sentence-a", japanese, lang="ja"),
            structured("div", "example-sentence-b", english, lang="en"),
        ]))
    return [{"type": "structured-content", "content": content}]


rows = []
tags = {}
for index, line in enumerate(Path("terms.tsv").read_text(encoding="utf8").splitlines(), 1):
    word, reading, rule, labels, meanings, *example = line.split("\t")
    codes = []
    for label in labels.split(","):
        code = label.lower().replace(" ", "-")
        tags[code] = [code, "partOfSpeech", 0, label, 0]
        codes.append(code)
    rows.append([word, reading, " ".join(codes), rule, 0, glossary(meanings, example), index, ""])
with ZipFile(out / "sample.zip", "w") as archive:
    archive.writestr(ZipInfo("index.json"), json.dumps({"title": "Sample dictionary", "revision": "1", "format": 3}))
    archive.writestr(ZipInfo("tag_bank_1.json"), json.dumps(list(tags.values())))
    archive.writestr(ZipInfo("term_bank_1.json"), json.dumps(rows, ensure_ascii=False))
