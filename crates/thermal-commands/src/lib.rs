//! Commands an app's interface calls in Rust, whatever draws that interface.
//!
//! A command has a name, JSON params and optional bytes. Handlers answer it
//! with JSON or bytes, right away or through a future. With the `bindings`
//! feature, typed commands and events also produce the TypeScript module
//! the interface imports to call them.

#[cfg(feature = "bindings")]
mod bindings;
mod command;
mod handlers;

#[cfg(feature = "bindings")]
pub use bindings::{AppEvent, Bytes, CommandBindings, TypedRequest, WithBody};
pub use command::{CommandError, CommandRequest, CommandResponse, CommandResult};
pub use handlers::{CommandFuture, CommandHandlers, CommandOutcome};
