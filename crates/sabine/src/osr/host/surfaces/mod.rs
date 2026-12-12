mod input;
mod pointer;

pub(super) use input::SurfaceInput;

use std::{os::fd::OwnedFd, sync::Arc};

use sabine_bridge::surface as commands;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::media::Events;
use crate::osr::control::ControlWriter;
use crate::surface::{Notice, SurfaceOptions};

use super::native::OsrNativeHost;
use super::page::BridgeRequest;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Create {
    #[serde(default)]
    input: bool,
    #[serde(default)]
    inhibit_shortcuts: bool,
}

#[derive(Deserialize)]
struct Target {
    id: u64,
}

#[derive(Deserialize)]
struct Press {
    id: u64,
    button: u32,
}

#[derive(Deserialize)]
struct Toggle {
    id: u64,
    #[serde(alias = "focused", alias = "locked", alias = "hovered")]
    enabled: bool,
}

impl OsrNativeHost {
    /// Answers a `sabine.surface.*` command from the page.
    pub(super) fn answer_surface(&mut self, request: &BridgeRequest) {
        let params = serde_json::from_str(request.payload).unwrap_or(Value::Null);
        let result = self.surface_command(request.command, params);
        self.send_bridge_response(request.browser_id, request.request_id, result);
        self.sync_media();
    }

    fn surface_command(&mut self, command: &str, params: Value) -> Result<Value, String> {
        let invalid = |error: serde_json::Error| format!("invalid {command} request: {error}");
        let missing = |id: u64| format!("native surface {id} does not exist");
        match command {
            commands::CREATE_COMMAND => {
                let create: Create = serde_json::from_value(params).map_err(invalid)?;
                let options = SurfaceOptions {
                    input: create.input,
                    inhibit_shortcuts: create.inhibit_shortcuts,
                };
                let writer = self.control_writer.clone();
                let id = self
                    .native_surfaces
                    .create(options, |id| surface_events(writer, id));
                Ok(json!({ "id": id }))
            }
            commands::DESTROY_COMMAND => {
                let Target { id } = serde_json::from_value(params).map_err(invalid)?;
                self.release_surface_input(id);
                self.native_surfaces
                    .destroy(id)
                    .then_some(Value::Null)
                    .ok_or_else(|| missing(id))
            }
            commands::SET_RECT_COMMAND => {
                let (id, rect) = crate::media::placement(params).map_err(invalid)?;
                self.native_surfaces
                    .set_rect(id, rect)
                    .then_some(Value::Null)
                    .ok_or_else(|| missing(id))
            }
            commands::HOVER_COMMAND => {
                let toggle: Toggle = serde_json::from_value(params).map_err(invalid)?;
                if !self.native_surfaces.set_hovered(toggle.id, toggle.enabled) {
                    return Err(missing(toggle.id));
                }
                self.surface_hover_changed();
                Ok(Value::Null)
            }
            commands::PRESS_COMMAND => {
                let Press { id, button } = serde_json::from_value(params).map_err(invalid)?;
                self.input_surface(id)?;
                self.surface_claimed(id, button);
                Ok(Value::Null)
            }
            commands::FOCUS_COMMAND => {
                let toggle: Toggle = serde_json::from_value(params).map_err(invalid)?;
                self.input_surface(toggle.id)?;
                self.focus_surface(toggle.enabled.then_some(toggle.id));
                Ok(Value::Null)
            }
            commands::LOCK_POINTER_COMMAND => {
                let toggle: Toggle = serde_json::from_value(params).map_err(invalid)?;
                self.input_surface(toggle.id)?;
                if toggle.enabled {
                    self.lock_surface_pointer(toggle.id)?;
                } else if self.surface_input.locked == Some(toggle.id) {
                    self.unlock_surface_pointer();
                }
                Ok(Value::Null)
            }
            commands::INHIBIT_SHORTCUTS_COMMAND => {
                let toggle: Toggle = serde_json::from_value(params).map_err(invalid)?;
                let options = self
                    .native_surfaces
                    .options(toggle.id)
                    .ok_or_else(|| missing(toggle.id))?;
                options.inhibit_shortcuts = toggle.enabled;
                if self.surface_input.focused == Some(toggle.id) {
                    self.inhibit_surface_shortcuts(toggle.enabled)?;
                }
                Ok(Value::Null)
            }
            _ => Err(format!("unknown native surface command {command}")),
        }
    }

    fn input_surface(&mut self, id: u64) -> Result<(), String> {
        match self.native_surfaces.options(id) {
            Some(options) if options.input => Ok(()),
            Some(_) => Err(format!("native surface {id} was created without input")),
            None => Err(format!("native surface {id} does not exist")),
        }
    }

    /// Hands surface `id` to the app that claimed it.
    pub(in crate::osr::host) fn connect_native_surface(&mut self, id: u64, socket: OwnedFd) {
        self.native_surfaces.connect(id, socket);
        self.sync_media();
    }

    /// Acts on what the surfaces' threads reported.
    pub(in crate::osr::host) fn deliver_surface_notices(&mut self) {
        for (id, notice) in self.native_surfaces.take_notices() {
            match notice {
                Notice::Blur if self.surface_input.focused == Some(id) => self.focus_surface(None),
                Notice::UnlockPointer if self.surface_input.locked == Some(id) => {
                    self.unlock_surface_pointer()
                }
                Notice::Gone => self.release_surface_input(id),
                _ => {}
            }
        }
        self.sync_media();
    }

    pub(in crate::osr::host) fn clear_native_surfaces(&mut self) {
        if let Some(id) = self.surface_input.focused {
            self.release_surface_input(id);
        }
        if let Some(id) = self.surface_input.locked {
            self.release_surface_input(id);
        }
        self.native_surfaces.clear();
    }
}

fn surface_events(writer: Option<Arc<ControlWriter>>, id: u64) -> Events {
    Arc::new(move |mut payload: Value| {
        payload["id"] = id.into();
        if let Some(writer) = &writer {
            let _ = writer.send(format!(
                "SABINE_BRIDGE_EVENT\t\"{}\"\t{payload}\n",
                commands::EVENT
            ));
        }
    })
}
