//! Request registration and cooperative cancellation shared by host sessions.

use crate::CancellationToken;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
};

const MAX_PRE_CANCELLED_IDS: usize = 256;

#[derive(Default)]
struct CancellationState {
    in_flight: HashMap<u64, Vec<(u64, CancellationToken)>>,
    pre_cancelled: VecDeque<u64>,
    next_slot_id: u64,
}

#[derive(Default)]
pub(super) struct CancellationRegistry {
    state: Mutex<CancellationState>,
}

impl CancellationRegistry {
    pub(super) fn register(self: &Arc<Self>, request_id: u64) -> RequestRegistration {
        let token = CancellationToken::default();
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(pos) = guard.pre_cancelled.iter().position(|&id| id == request_id) {
            guard.pre_cancelled.remove(pos);
            token.cancel();
        }
        guard.next_slot_id += 1;
        let slot_id = guard.next_slot_id;
        guard
            .in_flight
            .entry(request_id)
            .or_default()
            .push((slot_id, token.clone()));
        RequestRegistration {
            registry: Arc::clone(self),
            request_id,
            slot_id,
            token,
        }
    }

    pub(super) fn cancel(&self, request_id: u64) -> bool {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(tokens) = guard.in_flight.get(&request_id) {
            for (_, token) in tokens {
                token.cancel();
            }
            return true;
        }
        if !guard.pre_cancelled.contains(&request_id) {
            if guard.pre_cancelled.len() >= MAX_PRE_CANCELLED_IDS {
                guard.pre_cancelled.pop_front();
            }
            guard.pre_cancelled.push_back(request_id);
        }
        false
    }

    fn unregister(&self, request_id: u64, slot_id: u64) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(tokens) = guard.in_flight.get_mut(&request_id) {
            tokens.retain(|&(id, _)| id != slot_id);
            if tokens.is_empty() {
                guard.in_flight.remove(&request_id);
            }
        }
    }
}

pub(super) struct RequestRegistration {
    registry: Arc<CancellationRegistry>,
    request_id: u64,
    slot_id: u64,
    pub(super) token: CancellationToken,
}

impl Drop for RequestRegistration {
    fn drop(&mut self) {
        self.registry.unregister(self.request_id, self.slot_id);
    }
}
