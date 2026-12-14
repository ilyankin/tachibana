The files named `sdk-eval-*` are exact copies of `sdk-eval-v1.jsonl` and the two
`frequency-guarded/sdk-eval-guarded-v2-*` datasets from the evaluation dataset collection.
The crate includes them so schema and split tests work in a standalone checkout.
The copies preserve the source bytes, SHA-256 hashes, and `source_ref` and
`usage_terms` fields. The dictionary archives live outside this checkout.

## Label reader contrasts

Keep the [Kolobok](reader-contrast-kolobok.jsonl) and [NYARS](reader-contrast-nyars.jsonl)
cases in `tuning`. The example sentences are project-authored. Inspect each dictionary's original
bank rows when adding answers. A row that spells ます may describe a fish. Accept equivalent
kana and kanji articles when they express the same meaning.

1. Start from an existing case for that archive. Set a unique ID, source, document, phenomenon
   and primary UTF-8 byte position. Keep both ends of each half-open span on scalar boundaries.
2. For positives, list acceptable displayed spans and articles. Bank and row numbers start
   at one. Copy the exact term and reading. A positive without articles records a coverage gap.
3. Set optional `reader_labels.position_span` only where every character shares the same answer.
   In 食べました the stem 食べ and the auxiliary まし can invite different taps. The tap range
   must include the primary position and fit inside every acceptable displayed span.
4. Set `reader_labels.sense_annotated` only when the accepted rows distinguish the intended
   meaning. A row with several definitions cannot distinguish them. Use
   `reader_labels.preferred_spellings` for a separate headword preference.
5. Use `domain=negative` with empty answer and forbidden lists to require no words.
   A forbidden lemma or span instead rules out that match anywhere in the popup.
   If both lists are supplied, both constraints must match the same card.
6. Run the [word evaluation](../../../docs/evaluation/README.md#compare-reader-words).
   Check the affected IDs and denominators. Correct label errors against the archive and source
   sentence. Keep disagreements with the reader visible for review.
