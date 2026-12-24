use std::{collections::HashMap, sync::Arc};

use crate::{
    AnalyzedToken, DictionaryId, DictionaryInfo, Entry, EntryRef, Error, OwnedWord, SnapshotId,
    SourcedFrequency, Tag, TermMeta, WordId, resolution::grammar::PART_OF_SPEECH,
    storage::sqlite::TagBank,
};

const NAME: &str = "name";
/// Tag category of the conjugation form, which loaded words convey through match transformations.
pub(crate) const RULE: &str = "rule";

/// The articles, tags and metadata of a selected word.
#[derive(Debug, Clone)]
pub struct LoadedWord {
    word: OwnedWord,
    meta: TermMeta,
    term_tags: Vec<Tag>,
    sections: Vec<DictionarySection>,
}

impl LoadedWord {
    /// The word and its retained match evidence.
    pub fn word(&self) -> &OwnedWord {
        &self.word
    }

    /// The selection-local identifier of the word.
    pub fn word_id(&self) -> WordId {
        self.word.id()
    }

    /// Frequency, pitch and IPA metadata for this term and reading.
    pub fn meta(&self) -> &TermMeta {
        &self.meta
    }

    /// The merged term tags and any annotations supplied by the analyzer.
    pub fn term_tags(&self) -> &[Tag] {
        &self.term_tags
    }

    /// The dictionaries contributing articles, in session order.
    pub fn sections(&self) -> &[DictionarySection] {
        &self.sections
    }
}

/// The articles and definition tags from a single pinned dictionary snapshot.
#[derive(Debug, Clone)]
pub struct DictionarySection {
    dictionary_id: DictionaryId,
    snapshot_id: SnapshotId,
    title: String,
    tags: Vec<Tag>,
    articles: Vec<Article>,
}

impl DictionarySection {
    /// The dictionary's stable identifier.
    pub fn dictionary_id(&self) -> &DictionaryId {
        &self.dictionary_id
    }

    /// The pinned version of this dictionary.
    pub fn snapshot_id(&self) -> &SnapshotId {
        &self.snapshot_id
    }

    /// The display title used by the session.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The distinct definition tags in order of first appearance.
    pub fn tags(&self) -> &[Tag] {
        &self.tags
    }

    /// The selected dictionary rows in their match order within this section.
    pub fn articles(&self) -> &[Article] {
        &self.articles
    }
}

/// A snapshot-qualified dictionary row with its loaded body.
#[derive(Debug, Clone)]
pub struct Article {
    entry: EntryRef,
    body: Arc<Entry>,
}

impl Article {
    /// The reference identifying this dictionary row.
    pub fn entry(&self) -> &EntryRef {
        &self.entry
    }

    /// The dictionary entry as stored in its snapshot.
    pub fn body(&self) -> &Entry {
        &self.body
    }
}

pub(super) fn assemble(
    word: &OwnedWord,
    token: Option<&AnalyzedToken>,
    mut meta: TermMeta,
    bodies: &HashMap<EntryRef, Arc<Entry>>,
    banks: &HashMap<SnapshotId, &TagBank>,
    dictionaries: &HashMap<SnapshotId, &DictionaryInfo>,
) -> Result<LoadedWord, Error> {
    // Equal display values from the same source make one badge, even if the rows have different reading restrictions.
    let mut frequencies: Vec<SourcedFrequency> = Vec::new();
    for frequency in meta.frequencies.drain(..) {
        if !frequencies.iter().any(|known| {
            known.source == frequency.source
                && known.value.value == frequency.value.value
                && known.value.display == frequency.value.display
        }) {
            frequencies.push(frequency);
        }
    }
    meta.frequencies = frequencies;

    let mut sections: Vec<DictionarySection> = Vec::new();
    let mut ranked_term_tags = Vec::new();
    for matched in word.entries() {
        let entry = matched.entry();
        let snapshot = entry.snapshot();
        let section = match sections.last_mut() {
            Some(section) if &section.snapshot_id == snapshot => section,
            _ => {
                let dictionary = dictionaries
                    .get(snapshot)
                    .ok_or_else(|| Error::SnapshotUnavailable(snapshot.clone()))?;
                sections.push_mut(DictionarySection {
                    dictionary_id: dictionary.dictionary_id.clone(),
                    snapshot_id: snapshot.clone(),
                    title: dictionary.title.clone(),
                    tags: Vec::new(),
                    articles: Vec::new(),
                })
            }
        };
        let body = bodies
            .get(entry)
            .ok_or_else(|| Error::EntryNotFound(entry.clone()))?;
        let record = body.record();
        let bank = banks.get(snapshot).copied();
        for name in record
            .definition_tags
            .as_deref()
            .unwrap_or_default()
            .split_whitespace()
        {
            if !section.tags.iter().any(|tag| tag.name == name) {
                section.tags.push(tag_chip(name, bank));
            }
        }
        if !record.term_tags.is_empty() {
            ranked_term_tags.push((matched.evidence()[0].rank(), &record.term_tags, bank));
        }
        section.articles.push(Article {
            entry: entry.clone(),
            body: Arc::clone(body),
        });
    }

    // The first match supplies tag notes when dictionaries share a name and category.
    ranked_term_tags.sort_unstable_by_key(|(rank, _, _)| *rank);
    let mut term_tags = Vec::new();
    for (_, names, bank) in ranked_term_tags {
        for name in names.split_whitespace() {
            merge_tag(&mut term_tags, tag_chip(name, bank));
        }
        sort_term_tags(&mut term_tags);
    }
    if let Some(token) = token.filter(|_| word.uses_token_tags()) {
        let mut tags = token_tags(token);
        tags.retain(|tag| {
            tag.category != RULE && !term_tags.iter().any(|known| known.category == tag.category)
        });
        for tag in tags {
            merge_tag(&mut term_tags, tag);
        }
        sort_term_tags(&mut term_tags);
    }

    Ok(LoadedWord {
        word: word.clone(),
        meta,
        term_tags,
        sections,
    })
}

fn tag_chip(name: &str, bank: Option<&TagBank>) -> Tag {
    bank.and_then(|bank| bank.get(name))
        .cloned()
        .unwrap_or_else(|| new_tag(name, "", 0))
}

fn merge_tag(tags: &mut Vec<Tag>, tag: Tag) {
    match tags
        .iter_mut()
        .find(|known| known.name == tag.name && known.category == tag.category)
    {
        Some(known) => {
            known.order = known.order.min(tag.order);
            known.score = known.score.max(tag.score);
        }
        None => tags.push(tag),
    }
}

fn sort_term_tags(tags: &mut [Tag]) {
    // Keep the earlier display order when lowering a tag's order makes it tie with another category.
    tags.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.name.cmp(&b.name)));
}

fn new_tag(name: &str, category: &str, order: i64) -> Tag {
    Tag {
        name: name.to_owned(),
        category: category.to_owned(),
        order,
        notes: String::new(),
        score: 0,
    }
}

/// Builds the analyzer's tags for a token. Loaded words add only categories absent from dictionary tags.
pub(crate) fn token_tags(token: &AnalyzedToken) -> Vec<Tag> {
    if !token.has_word() {
        return Vec::new();
    }
    let (name, is_name) = token.display_part_of_speech();
    let mut tags = vec![new_tag(
        name,
        if is_name { NAME } else { PART_OF_SPEECH },
        0,
    )];
    if let Some(class) = token.conjugation_class() {
        tags.push(new_tag(class, PART_OF_SPEECH, 1));
    }
    if let Some(form) = token.conjugation_form() {
        tags.push(new_tag(form, RULE, 2));
    }
    tags
}
