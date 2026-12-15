//! Live handles are independent of the SQLite lock. An admitted load owns an Arc until it finishes.
use super::{ResolutionId, ResolveResponse, fail};
use crate::{
    OwnedResolution,
    contract::{ContractError, ContractErrorCode as Code},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

/// Maximum live resolutions per pinned session.
pub const MAX_RESOLUTIONS: u32 = 32;
/// Cumulative serialized selection budget per session (excludes loaded bodies).
pub const MAX_SELECTION_BYTES: u32 = 4 * 1024 * 1024;
/// Maximum uncompressed JSON size of a single v2 response.
pub const MAX_RESPONSE_BYTES: u32 = 16 * 1024 * 1024;
/// Maximum input IDs including duplicates, checked before building a load plan.
pub const MAX_SELECTED_WORDS: u32 = 1024;

pub(super) struct Stored {
    pub selection: OwnedResolution,
    pub response: ResolveResponse,
    pub bytes: usize,
}
#[derive(Default)]
struct State {
    last: u64,
    entries: HashMap<u64, Arc<Stored>>,
}
pub(crate) struct Registry {
    generation: String,
    state: Mutex<State>,
    pub(super) response_limit: usize,
    pub(super) selection_limit: usize,
}
impl Default for Registry {
    fn default() -> Self {
        Self {
            generation: uuid::Uuid::new_v4().to_string(),
            state: Mutex::default(),
            response_limit: MAX_RESPONSE_BYTES as usize,
            selection_limit: MAX_SELECTION_BYTES as usize,
        }
    }
}
impl Registry {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    // Resolve operations hold the SQLite lock until publication, including this reservation.
    pub(super) fn next(&self) -> Result<ResolutionId, ContractError> {
        let state = self.state();
        if state.entries.len() >= MAX_RESOLUTIONS as usize {
            return Err(fail(Code::ResolutionCapacity));
        }
        Ok(ResolutionId {
            generation: self.generation.clone(),
            sequence: state
                .last
                .checked_add(1)
                .ok_or_else(|| fail(Code::ResolutionCapacity))?,
        })
    }

    pub(super) fn publish(&self, stored: Stored) -> Result<(), ContractError> {
        let mut state = self.state();
        let used: usize = state.entries.values().map(|v| v.bytes).sum();
        if stored.bytes > self.selection_limit.saturating_sub(used) {
            return Err(fail(Code::ResolutionCapacity));
        }
        let id = stored.response.resolution_id.sequence;
        state.last = id;
        state.entries.insert(id, Arc::new(stored));
        Ok(())
    }

    fn owner(&self, id: &ResolutionId) -> Result<(), ContractError> {
        if id.generation != self.generation {
            return Err(fail(Code::ForeignResolution));
        }
        Ok(())
    }

    pub(super) fn acquire(&self, id: &ResolutionId) -> Result<Arc<Stored>, ContractError> {
        self.owner(id)?;
        self.state()
            .entries
            .get(&id.sequence)
            .cloned()
            .ok_or_else(|| fail(Code::StaleResolution))
    }

    pub(super) fn release(&self, id: &ResolutionId) -> Result<(), ContractError> {
        self.owner(id)?;
        let mut state = self.state();
        if id.sequence == 0 || id.sequence > state.last {
            return Err(fail(Code::StaleResolution));
        }
        state.entries.remove(&id.sequence);
        Ok(())
    }
}
