//! # eris-rust
//!
//! A Discord library for Rust, ported from [Eris](https://github.com/abalabahaha/eris):
//! one client that combines the REST API, the gateway (with sharding) and a shared cache,
//! with interactions, a prefix command framework and voice (DAVE included) behind cargo
//! features.
//!
//! The port is built milestone by milestone; `PLAN.md` at the root of the repository lists
//! them, and `cargo xtask parity` reports what remains against the Eris inventory.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
