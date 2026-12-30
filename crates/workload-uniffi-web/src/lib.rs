//! The WebAssembly build of `workload-uniffi`, for the Web and Node.js.
//!
//! `just uniffi` generates `workload_uniffi_module.rs`, which exports the functions of
//! `workload-uniffi` through wasm-bindgen.

#[cfg(target_arch = "wasm32")]
use workload_uniffi as _;

#[cfg(target_arch = "wasm32")]
#[rustfmt::skip]
mod workload_uniffi_module;
