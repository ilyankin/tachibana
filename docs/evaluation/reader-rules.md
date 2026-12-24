# Japanese reader rule inventory

See the [lexical cleanup](reader-lexical-cleanup.md) for the current reader and the
[refactoring report](reader-refactoring.md) for earlier removal experiments.
Use this inventory to choose the smallest stage that can explain a failed tap.
The [audit and implementation order](reader-layers.md) give measured outcomes and
acceptance criteria. Rows group rules with the same decision and failure mode.
Conjugation endings, character mappings and lexical entries are data within a family.
This inventory covers the native Japanese reader path, including its Extended
fallback. It excludes dictionary import format detection, storage tuning, generic
search and client rendering.

The history column records the earliest inspected baseline with the mechanism.
**V1** means tag v1.1.0, **pre** means the additional reader changes at 13a4e0f
before the v2 migration, **V2** indicates the native resolution pipeline, and
**local** marks changes first inspected in the working tree during the 2.0 audit.
A mechanism may have evolved since its first baseline. In v1 look under src/contract/analysis.rs, runtime.rs and
reader.rs for logic now in resolution, result and loaded.

P, E and G refer to probe, extra and gsd5 IDs in the [ledger](reader-layers-cases.tsv).
Examples exercise a scenario. Only rows with a named [switch](reader-layers-policies.tsv)
have an isolated policy comparison, and even those compare the configurations
described in the audit. A dash means the new sample does not provide a specific test.

## Source, spelling and morphology

See [source ranges](../../src/language/japanese.rs), [normalization](../../src/language/normalize.rs),
[classes and chain restrictions](../../src/language/deinflect.rs) and
[rule generation](../../src/language/deinflect/rules.rs).

| ID | History | Decision | Action and evidence |
| --- | --- | --- | --- |
| S1 | V1 | Tap-containing ranges, word characters, source length and candidate caps | Keep deterministic enumeration. Distinguish truncation from rejection. Limit experiment covers the result budget only. |
| S2 | pre | Reject inner digit and numeric separator splits before spending the budget | Keep shared with nested units. P069, E031–033. Add decimal and grouped-number negatives. |
| S3 | V1 | Middle-dot spans limited to 16 characters and two dots | Keep bounded. P070–071. Test both thresholds before changing. |
| S4 | V1 | Cluster edges, attached marks, variation selectors, ASCII boundaries and word end | Keep independent from ranking. P073 covers voicing only. Add selector and mixed-script edge tests. |
| N1 | V1 | Halfwidth kana, combining voicing, NFKC and variation selector paths | Keep the original spelling and path. P050/073. |
| N2 | V1 | Fullwidth alphanumeric variant at 2–12 characters excluding pure ASCII digits | Keep separate from numeric conversion. P069 only covers the reverse direction. |
| N3 | V1 | Arabic numerals 1–9999 with Japanese text, no leading zero, counter markers and quantifier heads | Keep counter data in normalization. E031–033 check neighboring units. Test 0, 01 and 10000. |
| N4 | V1 | Kanji variants, iteration and voicing, middle-dot removal | Keep mappings together. A literal match can mask unused rewrites in P054/055/070–072. |
| N5 | V1 | Kana folding in both directions, script boundaries, optional minimum length | Retain short candidates. The hira_min switch loses P051. |
| N6 | V1 | Prolonged vowels, emphatic repetition and small っ reduction at supported boundaries | Share path risk with guards. P056–058, E034–037 and G067. Keep a literal competitor. |
| N7 | V1 | Strip お, ご, 御 before a qualifying stem | Share stem facts with polite morphology and ranking. P019/020/077, E039/041. |
| N8 | pre | Whole みてー, みてぇ, みてえ → みたい | Keep a lexical variant with a comparison reading. E004–007. Remove repeated detection of this spelling in later layers once the path carries its role. |
| M1 | V1 | Reverse conjugation by class, legal inner steps, empty stems, depth, identity and exact-form guards | Keep the state machine. P000–011, E043–046. Separate class rejection from absent rows. |
| M2 | V1 | Regular く and う exceptions, ある negatives, いい forms, honorific verb lists, する and 来る alternations | Keep explicit paradigms. Suffix exclusions also affect compounds. Test unrelated compounds before shortening any list. E040 covers honorifics only. |
| M3 | V1 | Ichidan i/e-row or kanji, minimum stem, adjective word end and suru noun script checks | Keep as productive constraints. Audit the narrower kanji range against shared script predicates. P007/011/058. |
| M4 | V1 | Extended endings, stems, connective, auxiliary, passive, causative, potential, negative, te chains and contractions | Keep generation separate from choosing a visible end. E001/043–047, P059–061. Kansai is opt-in and unmeasured. |
| M5 | V1 | Honorific and humble prefixes, masu forms and noun stems | Merge prefix classification with N7, preserve class-specific eligibility. E040/041. |
| M6 | pre | Prefer desire before sentence-final な with a small punctuation list | Keep the preference within one article. Compare quotation and request readings before broadening punctuation. P075, E004–007. |

## Retrieval and ordering

See [retrieval](../../src/japanese_lookup/retrieval.rs),
[lexical ranking](../../src/japanese_lookup/lexical_ranking.rs), [cost](../../src/language/cost.rs),
[units](../../src/context.rs) and [personal names](../../src/context/katakana.rs).

| ID | History | Decision | Action and evidence |
| --- | --- | --- | --- |
| L1 | V1 | Extended forward priority from two characters, Contextual uses zero, reader hit and supplemental budgets 16 each | Keep profile differences explicit. Wide run tests first budget only. Multi-store supplementation needs a combined installation. |
| L2 | V1 | Known katakana personal name requires surface, lemma and normalized form in script before suppressing a folded path | Keep the name_filtered switch. For a known katakana common noun the same switch rejects a fold through ー that inflects it (データ as 出る), or loses a mark (シーカー as しか, カード as かど). ローカ for 廊下 loses none and stays. バーカ for 馬鹿 stays because UniDic tags the stressed adjectival nouns 形状詞可能. アンコー no longer finds 餡こ. P078. Share script features with R6 while retaining different acceptance for marks and halfwidth kana. |
| L3 | V1 | Non-OOV noun, A/B content units, longest first at parent start, component before parent inside | Keep nested switch. Distinguish unit eligibility from tap preference. G084/088/092, P042–049. |
| L4 | V1 | Unit span reservation before homophones, round-robin span diversification, post-rerank unit promotion | Keep reservation. Move final precedence to the end of context ordering with an explicit winner. Test units against expressions. |
| L5 | V1 | Dictionary priority, reverse kana, polite, colloquial, dot and iteration penalties, reading match, score, auxiliary depth, frequency and path ties | Preserve stable order in one comparator. Record first distinguishing key. Plain profile changes several keys together. |
| L6 | V1 | Weighted tie costs 1, 5, 15, 25 for normalization and 1 or 15 for morphology | Keep weighted_tie pending equal-score controls. No measured first-place gain. Avoid adding weights for individual words. |
| L7 | V1 | One-hop FormOf score and frequency improvement, bounded traversal, best path per article and span | Keep graph expansion and path deduplication separate. Add linked and unlinked equivalent entries. No isolated control here. |
| L8 | V1 | Demote stripped polite paths behind same-start alternatives of two or more characters or a tap-start competitor | Share prefix evidence with N7. P019/020, E039. |
| L9 | pre | Prefer desire trace before deduplication, preserve auxiliary alternative in groups of at least three | Preserve article order and document protected slot. E004–007 and P075. Test two versus three hits. |
| L10 | V1 | Extended-only capture repair with はがをにでともねよのて and continuous katakana checks | Keep a fallback without analyzer dependency. Share spelling evidence with C6. E048–050. |
| L11 | V1 | Extended-only nested compound promotion, including potential できる → する | Keep path comparison. P059–061. Add suppletive and literal homophone controls. |
| L12 | V1 | Extended-only final tail promotion for かな, よね, かよ, かね, だよね at clause end or before って | Bare と is ambiguous. Keep the same order regardless of the following verb. Test each tap separately. |

## Analyzer interpretation and contextual order

See [POS](../../src/context/pos.rs), [boundaries](../../src/context/boundaries.rs),
[guards](../../src/context/guards.rs), [reanalysis](../../src/context/reanalysis.rs) and [expressions](../../src/context/expression.rs).

| ID | History | Decision | Action and evidence |
| --- | --- | --- | --- |
| C1 | V1 | UniDic levels identify class, conjugation, grammatical role, suffix, OOV and content status | Keep source decoding together. Move lexical lists of formal nouns, keigo and tail verbs into named grammatical predicates with positive and negative tests. P037/038, E039–045. |
| C2 | V1 + pre | Candidate ends from negative continuation, explained inflections, たり/だり, っ, prohibitive な and polite tails | Share ending evidence with recovery. P008–011, E041/043–047. A longer chain can be legitimate. |
| C3 | V1 | Split ては, では, ても, でも after a continuous predicate and auxiliaries | Keep predicate requirement. E016/017 control noun contexts. Add positive predicate pairs. |
| C4 | V1 + pre | Stable boundary, lemma, classical verb and uninflected reading tiers | Keep reading switch pending homograph controls. P062/063. Separate surface and lemma readings. |
| C5 | pre | Prefixed headword spelling preference and optional normalized spelling within tied tiers | Keep broader normalized_spelling off. P052/065. Test surname and ordinary word collisions. |
| C6 | V1 | Conflicting shortening, stem reach, OOV veto, coherent normalization and edge particle capture | Keep a literal whole token if emphatic normalization cuts into the next known token. The same holds for a katakana fold, and for a hiragana run of up to four characters read as katakana (ふたりど). The particle_capture switch helps P030 but harms P051. Carry contradictory whole-word evidence into R7. |
| C7 | pre + local | spells_target allows literal or conjugated boundary repair, emphatic noun, number plus partial unit and prolonged sound across nouns | Generalize to an explicit relation between rival edges, rewrite and token support. G067, E031–037. Require negatives with real compounds. |
| C8 | V1 | Restore literal grammatical runs, suffix inside literal, linked literal fragment and same-article normalization | Keep whole-entry support. Replace repeated full-order resets with recorded vetoes after parity. P043, E050. |
| C9 | V1 + pre | Expression at start uses whole tokens, predicate tails, clause boundary, formal noun modifiers, adjectival copula and case particles | Keep structural tests and the kana switch. P035–038. Record scope before any later promotion. |
| C10 | V1 | Kana headword matching and five particle spellings 程, 迄, 位 for two forms, 丈 | Shared with R7 in [particle aliases](../../src/language/particles.rs). E008/009. Do not accept every spelling in every position. |
| C11 | V1 | かも, だが, のだ, ので, んだ, んで, clause-final pairs, special では and それ handling | Keep pair switches. P025–029, E010–017. Replace duplicate literals with one role-aware table. |
| C12 | V1 | Secondary adjective probe for crossing interjection, literal FormOf and prolonged spelling with rank constraints | Quarantine as narrow. Require an isolated on/off test before retaining the slot threshold. No confirmed trigger here. |
| C13 | pre | Reanalyze comparison after noun plus apparent verb and て before copula or な continuation | Keep the secondary probe isolated and bounded. E004–007 compare resemblance and desire. |
| C14 | local | Removed the lexical veto on directional motion after 風邪を引く | Keep the longer reading without independent evidence. See [known losses](reader-lexical-cleanup.md) and R13. |
| C15 | local | Confirm a disputed い boundary using a single dictionary spelling probe | Require adjacent known adjective and noun tokens with the expected reading. A prefix can leave part of the adjective inside a kana noun. Preserve the confirmed group during fragment filtering. |

## Filtering, recovery and display

See [grouping](../../src/resolution/grouping.rs), [eligibility](../../src/resolution/eligibility.rs),
[recovery](../../src/resolution/recovery.rs), [resolution](../../src/resolution.rs), [grammar](../../src/resolution/grammar.rs),
[ruby](../../src/language/ruby.rs), [result](../../src/result.rs) and
[loaded tags](../../src/loaded/presentation.rs).

| ID | History | Decision | Action and evidence |
| --- | --- | --- | --- |
| R1 | V1 → V2 | Group by term and reading, retain all paths and merge again after recovery | The leading path supplies the initial extent. See R13 for a supported alternative and R2 for ruby. |
| R2 | V1 → V2 | Confirm, contradict or ignore ruby and extend matching uninflected okurigana | Keep separate display range. No input ruby in this matrix. Test contradictory, empty and crossing bases through the host. |
| R3 | V1 + local | Closed-class inflection rejection with exceptions for an isolated pronoun/interjection imperative, a crossing volitional, and a predicate whose first kana was cut off as the particle か. か cannot ask at a clause start or, in a clause without a question word, after a nominal の, nor after a noun or a particle when a helper verb, auxiliary, interjection or geminate follows. と and し are left alone because of とか and しか. The longest path leads its homophones | Replace exceptions only with equivalent grammatical evidence. P021–024. A retained rank-six candidate still has an ordering issue. |
| R4 | V1 | A covering group suppresses fragment recovery. Otherwise look up normalized then lemma spelling and retain supported units | Test coverage per path and log which proof failed. G031/048/056/125. Avoid deleting a verified alternative solely for missing coverage. |
| R5 | local | Exact part, 非 + two or more kanji with ひ reading, noun plus suffix with one final kanji omitted, or literal crossing to next common noun | Replace fixed cut lengths with constituent and reading evidence. P045–049 and E023/024/027–030. Keep whole-word controls. |
| R6 | local | One proper-name fallback only without surviving unit or recovery. Literal edge, three katakana per side, hyphen or confirmed dictionary companion | Test separator, mark, short component and accidental geographic prefix separately. P039–041/079–082, E018–022. Companion presence alone cannot disambiguate intent. |
| R7 | V1 + pre + local | Protect the current expression leader or a long normalized prefix, compare small vowels and particle spellings, demote when a spelling exists, otherwise drop unexplained groups | Separate confidence from deletion. The without_particle_filter comparison covers the whole policy including polite handling. P051 and E016 disagree in direction. |
| R8 | pre → V2 | Polite ます/です recovery, header POS eligibility and auxiliary priority | Keep explicit unknown-POS behavior. Separate header decoding from eligibility. Add mixed tags and absent tags as controls. |
| R9 | local | Attach て/で, ます or validated た/だ after a known verb stem, using godan voicing | Use [shared endings](../../src/language/inflection.rs) with POS and adjacency checks. P000–007 and G011/018. Never extend solely by adjacent characters. |
| R10 | local | Recover lemma reading from っ plus う, つ or る before て/た if the preferred reading is absent | Keep the constrained recovery until a class-based reading path matches it. P000 versus P001/002. Do not infer arbitrary readings from spelling. |
| R11 | local | Prefer explicit auxiliary article after て. POS aliases differ between recovered eligibility and article preference | Decode aliases once while preserving the two roles. P016/017 need sense labels before scoring article order. |
| R12 | V2 | Merge direct and recovered rows, preserve primary path, fall back to token highlight, supplement missing tag categories only on covered known tokens | Keep as host behavior. G125 and P078 show why a token highlight cannot count as a loaded word. |
| R13 | local | [Select an existing shorter path](../../src/resolution/display.rs) for negative potential motion before a noun | Require the same article, a contiguous predicate and a dictionary phrase spanning an explicit object, を and the predicate. Preserve alternative paths and directional controls. |

The earlier [removal trials](reader-boundary-trials.tsv) retained C14, R5 and R6.
The [final cleanup](reader-lexical-cleanup.md) removed C14.
A zero delta alone does not establish that a rule is redundant.
