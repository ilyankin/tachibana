//! Compare native presentation with the original eager reader through its actual wire conversions.
use super::{Article, EntryRef, ReaderCardsResponse, Tag, TermMeta, analysis};
use crate::{Cards, TermKey};

pub(crate) fn compare_cards(
    native: &Cards,
    eager: &ReaderCardsResponse,
    dual: impl Fn(crate::Utf8Span) -> super::DualSpan,
) {
    assert_eq!(
        native.token().map(|t| analysis::info(t, dual(t.span))),
        eager.token
    );
    let tags = |tags: &[crate::Tag]| tags.iter().cloned().map(Tag::from).collect::<Vec<_>>();
    for card in native.cards() {
        let word = card.word();
        let key = TermKey::new(word.term(), word.reading());
        // A recovered lemma can repeat a shorter card. Keep the first span's token tags and every distinct article.
        let matches = eager
            .cards
            .iter()
            .filter(|c| c.word.term == key.term && c.word.reading == key.reading)
            .collect::<Vec<_>>();
        assert_eq!(tags(card.term_tags()), matches[0].term_tags);
        let meta = TermMeta::from_engine(&key, card.meta().clone());
        let mut sections = Vec::new();
        for original in &matches {
            assert_eq!(meta, original.meta);
            for section in &original.sections {
                if !sections.contains(&section.snapshot_id) {
                    sections.push(section.snapshot_id.clone());
                }
            }
        }
        assert_eq!(card.sections().len(), sections.len());
        for (section, snapshot) in card.sections().iter().zip(sections) {
            assert_eq!(section.snapshot_id().as_str(), snapshot);
            let expected = matches
                .iter()
                .flat_map(|c| &c.sections)
                .filter(|s| s.snapshot_id == snapshot);
            let mut definitions = Vec::new();
            let mut articles = Vec::new();
            for prior in expected {
                assert_eq!(section.dictionary_id().as_str(), prior.dictionary_id);
                assert_eq!(section.title(), prior.title);
                for tag in &prior.tags {
                    if !definitions.contains(tag) {
                        definitions.push(tag.clone());
                    }
                }
                for article in &prior.articles {
                    if !articles.contains(article) {
                        articles.push(article.clone());
                    }
                }
            }
            assert_eq!(tags(section.tags()), definitions);
            assert_eq!(
                section
                    .articles()
                    .iter()
                    .map(|a| Article::from_engine(&EntryRef::from(a.entry()), a.body()))
                    .collect::<Vec<_>>(),
                articles
            );
        }
    }
}
