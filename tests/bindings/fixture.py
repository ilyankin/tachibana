"""Two readings plus one word with sixteen large structured articles."""
import json
import sys
import zipfile

rows = [
    ["生", "なま", None, "", 0, ["raw"], 1, ""],
    ["生", "せい", None, "", 0, ["life"], 2, ""],
]
for n in range(16):
    content = {"tag": "span", "content": f"{n} " + "猫" * 21845}
    rows.append(["猫", "ねこ", None, "", 0, [{"type": "structured-content", "content": content}], n + 3, ""])
with zipfile.ZipFile(sys.argv[1], "x") as archive:
    archive.writestr("index.json", json.dumps({"title": "smoke", "revision": "1", "format": 3}))
    archive.writestr("term_bank_1.json", json.dumps(rows, ensure_ascii=False))
