//! kss as a library: the CLI (`src/main.rs`) and the desktop app (`kssui`)
//! are two front ends on the same store, key and agent code, so they cannot
//! drift apart.

pub mod agent;
pub mod claim;
pub mod crypto;
pub mod edit;
pub mod git;
pub mod import;
pub mod lockwatch;
pub mod ops;
pub mod platform;
pub mod store;
pub mod stores;

/// What `agent::unlock_with` takes, so a front end needs no `age` of its own.
pub use age::secrecy::SecretString;

/// What `kss --version` and `kssui --version` report: the release version, or
/// `git describe` for a build between releases (see `build.rs`).
pub const VERSION: &str = env!("KSS_BUILD_VERSION");
