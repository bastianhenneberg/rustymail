//! The binding generator as part of the project instead of a global install.
//!
//! A globally installed `uniffi-bindgen` has to match the version of the
//! `uniffi` dependency. If it differs, the bindings compile and are wrong at
//! runtime — the nastiest error this boundary can produce. Here it cannot
//! differ.

fn main() {
    uniffi::uniffi_bindgen_main()
}
