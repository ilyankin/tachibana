# Excerpts for independent manual review

The queue contains 60 excerpts from 60 ASDC dialogues excluded from the earlier collection queue.
Half were selected for the presence of katakana. The other half came from the remaining eligible candidates,
with no script requirement. See [selection-summary.json](selection-summary.json) and
[protocol.json](protocol.json) for the summary and parameters. The queue has no reference answers yet.

Read the excerpts in [review.md](review.md). The machine-readable [review-queue.jsonl](review-queue.jsonl)
has `null` for the tap, spans, lemmas, readings, dictionary entries, negative-case flag, and reviewer.
Each row has status `pending`. The queue requires annotation before use with `jpdict eval`.

## Selection and overlap

The seed was fixed before the katakana filter changed. Selection used no SDK or analyzer answers,
frequency data, dictionary coverage, or previous judgments. Each new dialogue contributed one utterance,
with adjacent utterances retained as context. All dialogues in the previous queue were excluded.

The overlap check compared the excerpts with earlier GSD and SDK samples, the old queue with context, and
excerpts already selected. It excluded exact matches after NFKC normalization and removal of whitespace,
punctuation, and symbols, and cases with character-trigram Jaccard similarity of at least 0.85. The protocol
records all input and ranking-source hashes from before selection. Shared topics, dialogue participants, and
paraphrases may still occur.

The sample is a new slice of the archived ASDC source. ASDC contains conversations about finding hotels.
The corpus authors applied NFKC normalization and corrected typos, so this sample cannot test original
halfwidth spellings. The domain and selection quotas limit what the sample can say about accuracy on general
Japanese text.

## Annotation

Work from a copy of the queue. The reviewer needs to read Japanese.

1. Choose a tap from the excerpt and adjacent utterances, then record its UTF-8 byte offset in `source_text`.
2. Record accepted spans, lemmas, readings, and whether the case is a name or a negative example before viewing
   search order. Keep multiple answers when context leaves the answer ambiguous.
3. Map the accepted answers to entries in each dictionary snapshot. Keep excerpts without entries in the set
   and record the missing entry as a coverage limitation.
4. Record the reviewer and status. Review disputed cases separately.

## Provenance and verification

Source corpus [megagonlabs/asdc](https://github.com/megagonlabs/asdc), commit
`f37d6575c73602adcb8ae3687520726793baa672`, by Megagon Labs, Yuta Hayashibe, and coauthors.
The corpus is licensed under [CC BY 4.0](LICENSE.txt). Each row records its source file link.
Extraction removed the delimiter `│` and converted `▁` to a newline.

Run from the crate root.

```sh
uv run --no-project scripts/prepare-reader-review.py \
  --sources ../docs/datasets/context-holdout-sources \
  --output docs/evaluation/horizon-3/review-v1 --check
uv run --no-project python -B -m unittest discover -s scripts/tests -p 'test_prepare_reader_review.py' -v
```

A successful check reproduces the same 60 rows and passes three selection tests. Generate a new sample in a new
directory because the generator refuses to overwrite an existing directory. The ranking source files recorded in
the protocol identify the selection-time code. The frozen queue is independent of later engine changes.
