//! The correlation ID never participates in cancellation or handle ownership.
mod model;
pub(crate) mod project;
mod registry;
use super::{
    CONTRACT_SCHEMA_VERSION, ContractError, ContractErrorCode as Code, HostSession,
    coordinates::{map_span, resolve_tap_position},
    limits,
};
use crate::{
    CancellationToken, JapaneseLookupOptions, LookupSession, OwnedResolution, Resolution,
    TextCoordinateMap, Utf8Span,
};
pub use model::*;
pub(super) use registry::Registry;
pub use registry::{MAX_RESOLUTIONS, MAX_RESPONSE_BYTES, MAX_SELECTED_WORDS, MAX_SELECTION_BYTES};

fn fail(code: Code) -> ContractError {
    ContractError::new(code, code.as_str(), None)
}

// One cancellation scope spans validation, waiting for SQLite, selection, loading and projection.
fn operation<T>(
    version: u32,
    id: u64,
    cancel: &CancellationToken,
    run: impl FnOnce() -> Result<T, ContractError>,
) -> Result<T, ContractError> {
    (|| {
        if version != CONTRACT_SCHEMA_VERSION {
            return Err(fail(Code::UnsupportedContractVersion));
        }
        cancel.check()?;
        run()
    })()
    .map_err(|err| err.for_request(id))
}

impl ResolveRequest {
    fn select<'a>(
        &self,
        session: &'a LookupSession,
        map: &TextCoordinateMap,
        cancel: &CancellationToken,
        options: Option<&JapaneseLookupOptions>,
    ) -> Result<(Resolution<'a>, super::DualOffset), ContractError> {
        let (offset, position) =
            resolve_tap_position(map, self.position, self.unit, Some(self.request_id))?;
        let mut ruby = Vec::with_capacity(self.ruby.len());
        for item in &self.ruby {
            let base = map_span(map, item.base, self.unit, self.request_id)?.utf8;
            ruby.push(crate::Ruby::new(
                Utf8Span::new(&self.text, base.start as usize..base.end as usize)?,
                &item.reading,
            ));
        }
        let mut tap = session
            .at(&self.text, offset)
            .context(self.context.unwrap_or_default())
            .cancellation(cancel)
            .with_ruby(&ruby);
        if let Some(max) = self.max_words {
            tap = tap.max_words(max);
        }
        let result = match options {
            Some(options) => tap.resolve_with_options(options)?,
            None => tap.resolve()?,
        };
        Ok((result, position))
    }
}

impl HostSession {
    /// Resolve once without loading bodies. Release the returned handle even for an empty selection.
    pub fn resolve(
        &self,
        request: &ResolveRequest,
        cancel: &CancellationToken,
    ) -> Result<ResolveResponse, ContractError> {
        operation(request.schema_version, request.request_id, cancel, || {
            limits::tap(&request.text, &request.ruby, request.request_id)?;
            let session = self.lock_session();
            cancel.check()?;
            let resolution_id = self.resolutions.next()?;
            let map = TextCoordinateMap::new(&request.text);
            let (result, position) = request.select(&session, &map, cancel, None)?;
            let selection = result.into_owned();
            let decision = project::decision(&map, position, &selection)?;
            let mut words = Vec::with_capacity(selection.words().len());
            for (index, native) in selection.words().iter().enumerate() {
                cancel.check()?;
                let id = SelectedWordId {
                    resolution_id: resolution_id.clone(),
                    index: u32::try_from(index).map_err(|_| fail(Code::LimitExceeded))?,
                };
                let (word, origins) = project::word(&map, native)?;
                words.push(SelectedWord { id, word, origins });
            }
            let response = ResolveResponse {
                schema_version: CONTRACT_SCHEMA_VERSION,
                request_id: request.request_id,
                resolution_id,
                decision,
                words,
            };
            let bytes = project::measure(&response, self.resolutions.response_limit)?;
            let stored = registry::Stored {
                selection,
                response: response.clone(),
                bytes,
            };
            cancel.check()?;
            self.resolutions.publish(stored)?;
            Ok(response)
        })
    }

    /// Release is idempotent for handles issued by this session. Admitted loads may finish.
    pub fn release_resolution(&self, id: &ResolutionId) -> Result<(), ContractError> {
        self.resolutions.release(id)
    }

    /// Load a subset in selection order. Validate every ID before touching SQLite.
    pub fn load_selected(
        &self,
        request: &LoadSelectedRequest,
        cancel: &CancellationToken,
    ) -> Result<LoadedCardsResponse, ContractError> {
        operation(request.schema_version, request.request_id, cancel, || {
            if request.word_ids.len() > MAX_SELECTED_WORDS as usize {
                return Err(fail(Code::LimitExceeded));
            }
            let stored = self.resolutions.acquire(&request.resolution_id)?;
            let words = stored.selection.words();
            let mut requested = vec![false; words.len()];
            for id in &request.word_ids {
                if id.resolution_id != request.resolution_id {
                    return Err(fail(Code::InvalidWordId));
                }
                *requested
                    .get_mut(id.index as usize)
                    .ok_or_else(|| fail(Code::InvalidWordId))? = true;
            }
            let selected = || {
                requested
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &yes)| yes.then_some(i))
            };
            let ids = selected().map(|i| words[i].id()).collect::<Vec<_>>();
            let session = self.lock_session();
            let loaded =
                session.load_selected_with_cancellation(&stored.selection, &ids, cancel)?;
            let mut cards = Vec::with_capacity(ids.len());
            if loaded.cards().len() != ids.len() {
                return Err(fail(Code::CorruptData));
            }
            for (i, card) in selected().zip(loaded.cards()) {
                cancel.check()?;
                if card.word_id() != words[i].id() {
                    return Err(fail(Code::CorruptData));
                }
                let chosen = &stored.response.words[i];
                cards.push(LoadedCard {
                    id: chosen.id.clone(),
                    card: project::card(card, chosen.word.clone()),
                });
            }
            let response = LoadedCardsResponse {
                schema_version: CONTRACT_SCHEMA_VERSION,
                request_id: request.request_id,
                resolution_id: request.resolution_id.clone(),
                decision: stored.response.decision.clone(),
                cards,
            };
            project::measure(&response, self.resolutions.response_limit)?;
            cancel.check()?;
            Ok(response)
        })
    }

    /// Resolve and load all cards in one operation without reserving a handle.
    pub fn lookup_cards(
        &self,
        request: &ResolveRequest,
        cancel: &CancellationToken,
    ) -> Result<CardsResponse, ContractError> {
        self.lookup_cards_inner(request, cancel, None)
            .map(|(response, _)| response)
    }

    // Evaluation retains the timed selection to score entries independently of loaded cards.
    pub(crate) fn lookup_cards_inner(
        &self,
        request: &ResolveRequest,
        cancel: &CancellationToken,
        options: Option<&JapaneseLookupOptions>,
    ) -> Result<(CardsResponse, OwnedResolution), ContractError> {
        operation(request.schema_version, request.request_id, cancel, || {
            limits::tap(&request.text, &request.ruby, request.request_id)?;
            let session = self.lock_session();
            cancel.check()?;
            let map = TextCoordinateMap::new(&request.text);
            let (result, position) = request.select(&session, &map, cancel, options)?;
            let loaded = result.load_cards_with_cancellation(cancel)?;
            let selection = result.into_owned();
            let decision = project::decision(&map, position, &selection)?;
            let mut cards = Vec::with_capacity(loaded.cards().len());
            for card in loaded.cards() {
                cancel.check()?;
                cards.push(project::card(card, project::word(&map, card.word())?.0));
            }
            let response = CardsResponse {
                schema_version: CONTRACT_SCHEMA_VERSION,
                request_id: request.request_id,
                decision,
                cards,
            };
            project::measure(&response, self.resolutions.response_limit)?;
            cancel.check()?;
            Ok((response, selection))
        })
    }
}

#[cfg(all(test, feature = "import", not(target_family = "wasm")))]
mod tests;
