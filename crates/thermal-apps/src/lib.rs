//! What an app is, whatever draws it: its `App.toml`, the development and
//! production identities it runs under, its sandbox and where it updates from.

mod environment;
pub mod manifest;
mod sandbox;
pub mod updates;

pub use environment::AppEnvironment;
pub use sandbox::{Sandbox, SandboxSection, talk_target};
