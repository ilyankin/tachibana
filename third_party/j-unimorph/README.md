# J-UniMorph reference paradigms

`paradigms.tsv` is a subset of the `jpn` file from
[cl-tohoku/J-UniMorph](https://github.com/cl-tohoku/J-UniMorph) at commit
`e349905eb318471a3ddafd3faf9b3f96c227d425`. Kosuke Matsuzaki and coauthors published
[J-UniMorph at SIGMORPHON 2024](https://aclanthology.org/2024.sigmorphon-1.2/) under
[CC BY 4.0](LICENSE.txt). The subset preserves the source word forms and labels.

[`provenance.json`](provenance.json) records the hashes of the source and subset,
lexemes, classes, selection criteria, and exclusions. The subset contains 1,158
rows for 14 verbs and 73 feature bundles. Tests cover 1,094 rows. They look up
each lemma–form pair once even if the source assigns it more than one label.
The expected forms come from the dataset.

## Test scope

The subset includes Ichidan, Godan verbs with all endings, Suru, Kuru, and separate
entries for `行く` and `ある`. The generator excludes honorific substitutions
(`FORM`, `ELEV`, `HUMB`) and standalone `な` and `ないで` constructions before selecting rows.

The TSV retains another 64 rows outside supported coverage.

| Reason | Rows | Treatment |
|---|---|---|
| Suppletive `ない` for `ある` | 9 | The SDK's reverse suffix rules do not link the standalone adjective to `ある` |
| `ある` rows with a missing stem, such as `れる` and `せる` | 40 | The source entries need a separate linguistic review |
| Short causative of Suru and Kuru | 12 | The current `ShortCausative` group covers Ichidan and Godan |
| Short causative-passive `話さされる` and its forms | 3 | The current rules exclude this contraction for verbs ending in `-す` |

`scope_exclusions` identifies these rows by lemma, form, and features. The tests
verify that each exclusion exists in the source subset. The excluded rows carry
no expected lookup outcome. Review them as a separate change to supported coverage.

[`tests/paradigms.rs`](../../tests/paradigms.rs) covers the supported subset through
public lookup, checking `InflectionClass` compatibility and source spans. Handwritten
control pairs for i-adjectives, `いい/よい`, `問う`, and honorific verbs supplement the
source and are outside its statistics. One form of each lemma is tested after an
emoji to check the UTF-8 and UTF-16 coordinates. The [inflection tables](../../tests/cases/forms.md)
also check negative cases and lookup budgets.

## Reproduce the subset

From the crate root, download the pinned file and check the extraction.

```sh
gh api -H 'Accept: application/vnd.github.raw+json' \
  'repos/cl-tohoku/J-UniMorph/contents/jpn?ref=e349905eb318471a3ddafd3faf9b3f96c227d425' \
  > /private/tmp/junimorph-jpn.tsv
uv run --no-project scripts/junimorph-fixture.py /private/tmp/junimorph-jpn.tsv --check
cargo test --locked --test it paradigms::
```

Expect a successful check of 1,158 rows and two passing Rust tests. To update the
subset, select a new revision and review its data changes. The generator verifies
the input SHA-256 before it writes files.
