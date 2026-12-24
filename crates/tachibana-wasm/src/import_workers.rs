//! Import workers: other instances of this module that prepare term banks and exchange bytes with the importing one.

use std::{
    pin::Pin,
    task::{Context, Poll},
};

use js_sys::{Promise, Uint8Array};
use tachibana::import_workers::{BankPreparer, BankWorkers};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::JsFuture;

use crate::error::into_js_error;

#[wasm_bindgen(typescript_custom_section)]
const IMPORT_WORKERS: &str = r#"
/** Runs an `ImportBankPreparer` in each of several Web Workers for `WasmEngine.install_with_workers`. */
export interface ImportWorkers {
  /** Starts the workers with the compression dictionary; returns how many banks may be in work at once, 0 for none. */
  start(dictionary: Uint8Array): number;
  /** Resolves to the result of `ImportBankPreparer.prepare`, or to `undefined` if the worker failed. */
  prepare(bank: bigint, maxRowBytes: number, json: Uint8Array): Promise<Uint8Array | undefined>;
}
"#;

#[wasm_bindgen]
extern "C" {
    /// The JavaScript object that starts the workers and passes the banks on.
    #[wasm_bindgen(typescript_type = "ImportWorkers")]
    pub type ImportWorkers;

    #[wasm_bindgen(method, catch)]
    fn start(this: &ImportWorkers, dictionary: Uint8Array) -> Result<u32, JsValue>;

    #[wasm_bindgen(method, catch)]
    fn prepare(
        this: &ImportWorkers,
        bank: u64,
        max_row_bytes: u32,
        json: Uint8Array,
    ) -> Result<Promise, JsValue>;
}

/// The compiled module, to start the import workers without fetching and compiling it again.
#[wasm_bindgen(unchecked_return_type = "WebAssembly.Module")]
pub fn compiled_module() -> JsValue {
    wasm_bindgen::module()
}

/// The import worker's side: turns the JSON of a term bank into rows ready for the database.
#[wasm_bindgen]
pub struct ImportBankPreparer(BankPreparer);

#[wasm_bindgen]
impl ImportBankPreparer {
    /// Takes the compression dictionary of the import.
    #[wasm_bindgen(constructor)]
    pub fn new(dictionary: Vec<u8>) -> Result<Self, JsValue> {
        BankPreparer::new(dictionary)
            .map(Self)
            .map_err(|error| into_js_error(error.into()))
    }

    /// Returns `undefined` for a bank with an error, which the importing instance then finds itself.
    pub fn prepare(&mut self, bank: u64, max_row_bytes: u32, json: &[u8]) -> Option<Uint8Array> {
        let rows = self.0.prepare(bank, max_row_bytes as usize, json)?;
        Some(Uint8Array::from(rows.as_slice()))
    }
}

/// Any failure on the JavaScript side counts as a worker that did not answer.
pub(crate) struct JsWorkers(pub ImportWorkers);

impl BankWorkers for JsWorkers {
    type Reply = Reply;

    fn start(&self, dictionary: &[u8]) -> usize {
        self.0
            .start(Uint8Array::from(dictionary))
            .map_or(0, |capacity| capacity as usize)
    }

    fn prepare(&self, bank: u64, max_row_bytes: usize, json: Vec<u8>) -> Reply {
        let max_row_bytes = u32::try_from(max_row_bytes).unwrap_or(u32::MAX);
        let promise = self
            .0
            .prepare(bank, max_row_bytes, Uint8Array::from(json.as_slice()));
        Reply(promise.ok().map(JsFuture::from))
    }
}

pub(crate) struct Reply(Option<JsFuture>);

impl Future for Reply {
    type Output = Option<Vec<u8>>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let Some(promise) = &mut self.0 else {
            return Poll::Ready(None);
        };
        Pin::new(promise).poll(context).map(|reply| {
            let reply = reply.ok()?.dyn_into::<Uint8Array>().ok()?;
            Some(reply.to_vec())
        })
    }
}
