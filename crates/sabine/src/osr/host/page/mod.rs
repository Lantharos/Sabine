mod activation;
mod clipboard;
mod displays;
mod files;
mod media;
mod notification_images;
mod notifications;
#[cfg(target_os = "linux")]
mod paste_gesture;
mod permissions;
mod restore;
mod shell;

pub(super) use displays::Displays;
pub(super) use permissions::PagePermissions;

#[cfg(target_os = "linux")]
pub(super) use restore::window_memory;

use sabine_bridge::{
    ACTIVATION_TOKEN_COMMAND, APPEARANCE_COMMAND, CHOOSE_FOLDER_COMMAND, CONTROLS_OVERLAY_COMMAND,
    DISPLAYS_COMMAND, DRAG_FILES_COMMAND, HOLD_REVEAL_COMMAND, IDENTIFIER_COMMAND,
    INHIBIT_SHORTCUTS_COMMAND, KEEP_STATE_COMMAND, OPEN_LINK_COMMAND, PAGE_ZOOM_COMMAND,
    PRINT_FILES_COMMAND, RESTORED_STATE_COMMAND, REVEAL_COMMAND, SET_CONTROL_REGIONS_COMMAND,
    SET_REGIONS_COMMAND, SHOW_FOLDER_COMMAND, WINDOW_CONTROL_COMMAND,
};

use super::native::OsrNativeHost;

/// A page's bridge call, as the browser host forwards it.
pub(super) struct BridgeRequest<'a> {
    pub(super) browser_id: &'a str,
    pub(super) request_id: &'a str,
    pub(super) command: &'a str,
    pub(super) payload: &'a str,
}

impl<'a> BridgeRequest<'a> {
    fn parse(line: &'a str) -> Option<Self> {
        let mut parts = line.splitn(6, '\t');
        if parts.next()? != "SABINE_BRIDGE_REQUEST" {
            return None;
        }
        let browser_id = parts.next()?;
        let request_id = parts.next()?;
        let _ = parts.next()?;
        let command = parts.next()?;
        let payload = parts.next()?;
        Some(Self {
            browser_id,
            request_id,
            command,
            payload,
        })
    }
}

impl OsrNativeHost {
    fn answer_set_regions(&mut self, request: &BridgeRequest) {
        let result = serde_json::from_str::<serde_json::Value>(request.payload)
            .map(|regions| {
                self.set_regions(crate::osr::protocol::regions_from_json(Some(&regions)))
            })
            .map(|()| serde_json::Value::Null)
            .map_err(|error| error.to_string());
        self.send_bridge_response(request.browser_id, request.request_id, result);
    }

    fn answer_set_control_regions(&mut self, request: &BridgeRequest) {
        let result = serde_json::from_str::<serde_json::Value>(request.payload)
            .map(|regions| {
                self.set_control_regions(crate::osr::protocol::control_regions_from_json(Some(
                    &regions,
                )))
            })
            .map(|()| serde_json::Value::Null)
            .map_err(|error| error.to_string());
        self.send_bridge_response(request.browser_id, request.request_id, result);
    }

    fn answer_window_control(&mut self, request: &BridgeRequest) {
        let result = serde_json::from_str(request.payload)
            .map_err(|error| error.to_string())
            .and_then(|control| self.apply_window_control(control))
            .map(|()| serde_json::Value::Null);
        self.send_bridge_response(request.browser_id, request.request_id, result);
    }

    fn follow_page_zoom(&mut self, request: &BridgeRequest) {
        #[derive(serde::Deserialize)]
        struct PageZoom {
            factor: f64,
        }
        if let Ok(zoom) = serde_json::from_str::<PageZoom>(request.payload) {
            self.set_page_zoom(zoom.factor);
        }
    }

    fn answer_drag_files(&mut self, request: &BridgeRequest) {
        #[derive(serde::Deserialize)]
        struct DragFiles {
            files: Vec<String>,
        }
        let result = serde_json::from_str::<DragFiles>(request.payload)
            .map(|drag| {
                self.set_page_drag_files(
                    drag.files
                        .iter()
                        .filter_map(|uri| url::Url::parse(uri).ok()?.to_file_path().ok())
                        .collect(),
                )
            })
            .map(|()| serde_json::Value::Null)
            .map_err(|error| error.to_string());
        self.send_bridge_response(request.browser_id, request.request_id, result);
    }

    /// Answers the bridge commands that act on this window. Returns false for
    /// every other command so it reaches the app.
    pub(super) fn answer_window_bridge_request(&mut self, line: &str) -> bool {
        let Some(request) = BridgeRequest::parse(line) else {
            return false;
        };
        match request.command {
            INHIBIT_SHORTCUTS_COMMAND => self.answer_inhibit_shortcuts(&request),
            SET_REGIONS_COMMAND => self.answer_set_regions(&request),
            SET_CONTROL_REGIONS_COMMAND => self.answer_set_control_regions(&request),
            WINDOW_CONTROL_COMMAND => self.answer_window_control(&request),
            DISPLAYS_COMMAND => self.answer_displays(&request),
            PAGE_ZOOM_COMMAND => self.follow_page_zoom(&request),
            DRAG_FILES_COMMAND => self.answer_drag_files(&request),
            APPEARANCE_COMMAND => self.send_bridge_response(
                request.browser_id,
                request.request_id,
                Ok(self.appearance_json()),
            ),
            HOLD_REVEAL_COMMAND => {
                self.hold_reveal();
                self.send_bridge_response(
                    request.browser_id,
                    request.request_id,
                    Ok(serde_json::Value::Null),
                );
            }
            REVEAL_COMMAND => {
                self.reveal_page();
                self.send_bridge_response(
                    request.browser_id,
                    request.request_id,
                    Ok(serde_json::Value::Null),
                );
            }
            ACTIVATION_TOKEN_COMMAND => self.answer_activation_token(&request),
            IDENTIFIER_COMMAND => self.answer_identifier(&request),
            RESTORED_STATE_COMMAND => self.answer_restored_state(&request),
            KEEP_STATE_COMMAND => self.keep_state(&request),
            PRINT_FILES_COMMAND => self.answer_print(&request),
            OPEN_LINK_COMMAND => self.answer_open_link(&request),
            SHOW_FOLDER_COMMAND => self.answer_show_folder(&request),
            CHOOSE_FOLDER_COMMAND => self.answer_choose_folder(&request),
            CONTROLS_OVERLAY_COMMAND => self.send_bridge_response(
                request.browser_id,
                request.request_id,
                Ok(self.controls_overlay()),
            ),
            command if command.starts_with(sabine_bridge::media::COMMAND_PREFIX) => {
                self.answer_media(&request)
            }
            #[cfg(target_os = "linux")]
            command if command.starts_with(sabine_bridge::surface::COMMAND_PREFIX) => {
                self.answer_surface(&request)
            }
            command if command.starts_with(sabine_bridge::NOTIFICATION_COMMAND_PREFIX) => {
                self.answer_notification(&request)
            }
            command if command.starts_with(sabine_bridge::clipboard::COMMAND_PREFIX) => {
                self.answer_clipboard(&request)
            }
            command if command.starts_with(sabine_bridge::menu::COMMAND_PREFIX) => {
                self.answer_menu(&request)
            }
            sabine_bridge::menu::DIALOG_COMMAND => self.show_page_dialog(&request),
            sabine_bridge::menu::ALERT_COMMAND => self.show_page_alert(&request),
            _ => return false,
        }
        true
    }
}
