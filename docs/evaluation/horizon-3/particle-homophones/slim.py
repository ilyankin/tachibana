"""Reduce a `reader_taps --cards dump` stream to [utf8 position, token lemma, card terms] per tap.

Usage: reader_taps ... dump | python3 -I slim.py > taps.jsonl
"""

import json
import sys

for line in sys.stdin:
    response = json.loads(line)
    token = response.get("token") or {}
    terms = [card["word"]["term"] for card in response["cards"]]
    print(json.dumps([response["resolved_position"]["utf8"], token.get("lemma"), terms], ensure_ascii=False))
