//! Structured contract error conversion across the WebAssembly boundary.

use tachibana::contract::{ContractError, ContractErrorCode};
use tsify::Tsify;
use wasm_bindgen::JsValue;

/// Serializes a [`ContractError`] to a JS object matching the generated TypeScript `ContractError` interface.
pub(crate) fn into_js_error(error: ContractError) -> JsValue {
    error
        .into_js()
        .map(Into::into)
        .unwrap_or_else(|_| JsValue::from_str(&error.message))
}

pub(crate) fn storage_error(message: impl Into<String>) -> JsValue {
    into_js_error(ContractError::new(
        ContractErrorCode::Storage,
        message,
        None,
    ))
}

pub(crate) fn invalid_argument(message: impl Into<String>) -> JsValue {
    into_js_error(ContractError::new(
        ContractErrorCode::InvalidArgument,
        message,
        None,
    ))
}

pub(crate) fn context_error(message: impl Into<String>) -> JsValue {
    into_js_error(ContractError::new(
        ContractErrorCode::ContextAnalysis,
        message,
        None,
    ))
}
