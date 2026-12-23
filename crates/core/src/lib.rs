//! Core logic for Mr. Usage.
//!
//! Everything security-relevant lives here so it can be tested with plain
//! `cargo test` and audited without a webview in the picture.

pub mod alerts;
#[cfg(any(test, feature = "fuzzing"))]
pub mod fuzz;
pub mod keystore;
pub mod level;
pub mod net;
pub mod placement;
pub mod poller;
pub mod provider;
pub mod providers;
pub mod redact;
pub mod requests;
pub mod settings;
pub mod updates;
pub mod wipe;

/// Keystore service name. Every key is stored under this service with the
/// provider id as the account name.
pub const SERVICE: &str = "mr-usage";
