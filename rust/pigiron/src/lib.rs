#![forbid(unsafe_code)]

//! PigIron's incremental implementation of the reviewed VM contracts.
pub mod artifact;
pub mod compiler;
pub mod heap;
mod number;
pub mod program_wire;
mod realm_manifest;
mod regexp;
pub mod store;
pub mod syntax;
pub mod vm;

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
pub mod sqlite;
