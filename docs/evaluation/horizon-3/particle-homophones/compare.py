"""Compare two slim tap files (policy off and on) of the same corpus.

Usage: python3 -I compare.py <corpus.txt> <off.jsonl> <on.jsonl> <changes.jsonl>

Prints the number of taps, changed card lists, first-card changes and empty responses, and writes every changed tap
with its sentence. A tap belongs to the next sentence when its position does not grow.
"""

import collections
import json
import sys

corpus, off_path, on_path, changes_path = sys.argv[1:5]
sentences = [line.rstrip("\n") for line in open(corpus, encoding="utf-8")]


def taps(path):
    previous, sentence = None, -1
    for line in open(path, encoding="utf-8"):
        position, lemma, cards = json.loads(line)
        if previous is None or position <= previous:
            sentence += 1
        previous = position
        yield sentence, position, lemma, cards


total = changed = empty_off = empty_on = 0
first = collections.Counter()
with open(changes_path, "w", encoding="utf-8") as changes:
    for (sentence, position, lemma, off), (_, _, _, on) in zip(taps(off_path), taps(on_path)):
        total += 1
        empty_off += not off
        empty_on += not on
        if off == on:
            continue
        changed += 1
        pair = (lemma, off[0] if off else None, on[0] if on else None)
        if pair[1] != pair[2]:
            first[pair] += 1
        text = sentences[sentence].encode()
        marked = text[:position].decode() + "［" + (lemma or "") + "］" + text[position:].decode()
        row = {"sentence": sentence, "utf8": position, "text": marked, "token": lemma, "off": off[:5], "on": on[:5]}
        changes.write(json.dumps(row, ensure_ascii=False) + "\n")
print(f"taps {total} changed {changed} first-card changes {sum(first.values())} empty {empty_off} -> {empty_on}")
for (lemma, before, after), count in first.most_common(25):
    print(f"{count}\t{lemma}\t{before} -> {after}")
