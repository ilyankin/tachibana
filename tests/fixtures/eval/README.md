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
   If both lists are supplied, both constraints must match the same word.
6. Run the [word evaluation](../../../docs/evaluation/README.md#compare-reader-words).
   Check the affected IDs and denominators. Correct label errors against the archive and source
   sentence. Keep disagreements with the reader visible for review.

## Run the reader audit controls

Run `reader-audit-kolobok.jsonl` and `reader-audit-nyars.jsonl` separately from the frozen
controls. Both reuse the sentence in `guarded-v2-0003` with a reviewed progressive span.
Keep them in tuning to avoid counting the same document twice. Empty accepted entries
for standalone 文 in NYARS record missing coverage. See the
[paired results](../../../docs/evaluation/reader-selection.md#follow-up-on-senses-and-spans).

## Check compound components and verb spans

Run [Kolobok](reader-components-kolobok.jsonl) and [NYARS](reader-components-nyars.jsonl)
as separate tuning sets. Each reuses ten sentences from the second GSD sample. Keep the
original IDs for comparison and exclude these rows from held-out totals. Check every
character of ソフト and 売品. For verbs, tap the stem and check the complete highlighted
form. The [label review](../../../docs/evaluation/reader-components.md#reviewed-labels)
records the dictionary spellings and span decisions.

## Check reviewed GSD labels

Use [Kolobok](reader-reviewed-kolobok.jsonl) and [NYARS](reader-reviewed-nyars.jsonl) in
separate tuning runs. Each reuses 12 IDs from the third GSD sample. Keep the original
automatic answers in the regression matrix. The [review](../../../docs/evaluation/reader-recovery.md#reviewed-labels)
explains the accepted rows, auxiliary spans and the two remaining lower ranks.
