#![forbid(unsafe_code)]

fn main() {
    uniffi_bindgen_java::run_main().expect("uniffi-bindgen-java failed");
}
