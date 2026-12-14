//! Test-only UniFFI surface over the real host records.
#![forbid(unsafe_code)]
use std::sync::Arc;
use tachibana::{CancellationToken, contract::*};

uniffi::setup_scaffolding!();

#[derive(Debug, uniffi::Error)]
pub enum Failure {
    Host {
        code: ContractErrorCode,
        request_id: Option<u64>,
    },
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Failure {}
impl From<ContractError> for Failure {
    fn from(e: ContractError) -> Self {
        Self::Host {
            code: e.code,
            request_id: e.request_id,
        }
    }
}

#[derive(uniffi::Object, Default)]
pub struct Operation(CancellationToken);
#[uniffi::export]
impl Operation {
    #[uniffi::constructor]
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.cancel()
    }
}

#[derive(uniffi::Object)]
pub struct Reader(HostSession);
#[uniffi::export]
impl Reader {
    #[uniffi::constructor]
    pub fn new(path: String) -> Result<Self, Failure> {
        Ok(Self(
            HostEngine::open(path, &HostEngineOptions::default())?.session()?,
        ))
    }
    pub fn resolve(
        &self,
        request: ResolveRequest,
        op: Arc<Operation>,
    ) -> Result<ResolveResponse, Failure> {
        Ok(self.0.resolve(&request, &op.0)?)
    }
    pub fn lookup_words(
        &self,
        request: ResolveRequest,
        op: Arc<Operation>,
    ) -> Result<LookupWordsResponse, Failure> {
        Ok(self.0.lookup_words(&request, &op.0)?)
    }
    pub fn load_selected(
        &self,
        request: LoadSelectedRequest,
        op: Arc<Operation>,
    ) -> Result<LoadSelectedResponse, Failure> {
        Ok(self.0.load_selected(&request, &op.0)?)
    }
    pub fn release_resolution(&self, id: ResolutionId) -> Result<(), Failure> {
        Ok(self.0.release_resolution(&id)?)
    }
}
