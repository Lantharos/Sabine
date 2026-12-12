//! Native surface bridge command names.
//!
//! Pages place holes their app fills with its own frames. The window host
//! answers `sabine.surface.*` commands itself.

pub const COMMAND_PREFIX: &str = "sabine.surface.";

pub const CREATE_COMMAND: &str = "sabine.surface.create";
pub const DESTROY_COMMAND: &str = "sabine.surface.destroy";
pub const SET_RECT_COMMAND: &str = "sabine.surface.setRect";
pub const FOCUS_COMMAND: &str = "sabine.surface.focus";
pub const HOVER_COMMAND: &str = "sabine.surface.hover";
pub const PRESS_COMMAND: &str = "sabine.surface.press";
pub const LOCK_POINTER_COMMAND: &str = "sabine.surface.lockPointer";
pub const INHIBIT_SHORTCUTS_COMMAND: &str = "sabine.surface.inhibitShortcuts";

/// Event every native surface reports through, tagged with its `id` and `type`.
pub const EVENT: &str = "sabine.surface";

pub(super) const COMMANDS: [&str; 8] = [
    CREATE_COMMAND,
    DESTROY_COMMAND,
    SET_RECT_COMMAND,
    FOCUS_COMMAND,
    HOVER_COMMAND,
    PRESS_COMMAND,
    LOCK_POINTER_COMMAND,
    INHIBIT_SHORTCUTS_COMMAND,
];
