# Minimal reproducer: `uniffi-bindgen-kotlin-jni 0.33.0` rejects external `#[non_exhaustive]` structs (`E0639`)

When a library crate defines `#[non_exhaustive]` UniFFI records (like `tachibana::contract`) and keeps
`#![forbid(unsafe_code)]`, the JNI scaffolding must live in a separate crate (`repro-scaffolding`).
`uniffi-bindgen-kotlin-jni 0.33.0` emits struct-literal construction (`::repro_dto::SampleDto { ... }`)
inside that external scaffolding crate, which Rust rejects with `E0639: cannot create non-exhaustive struct
using struct expression`.

## Reproduce

```sh
RUSTUP_TOOLCHAIN= cargo check --manifest-path experiments/ffi-benchmark/mozilla-033/repro-non-exhaustive/Cargo.toml
```

Expected failure: `error[E0639]: cannot create non-exhaustive struct using struct expression` in generated
`uniffi_bindgen_kotlin_jni.uniffi.rs` (plus `E0133` `unsafe_op_in_unsafe_fn` warnings under Rust 2024).
