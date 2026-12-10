mod bindings;
mod emitter;
mod events;
pub(crate) mod frame;
mod listeners;
mod request_dispatch;
mod writer;

pub(crate) use bindings::export_requested_bindings;
pub use emitter::BridgeEventEmitter;
pub use emitter::{
    ALERT_BUTTON_LIMIT, Alert, AlertAnswer, AlertButton, AlertReply, AlertRole, DialogAnswer,
    DialogInput, DialogReply, MessageDialog,
};
pub(crate) use emitter::{APP_MENU_LINE, AlertRequest, DIALOG_ANSWER_LINE, dialog_answer};
#[cfg(target_os = "linux")]
pub(crate) use events::CLOSING_LINE;
pub(crate) use events::{
    FOCUSED_LINE, HostWindowRegistry, QUIT_REQUESTED_LINE, parse_host_control,
    platform_event_payload, power_source_json, prepare_bridge_command, spawn_host_reader,
};
pub(crate) use writer::BridgeWriter;
