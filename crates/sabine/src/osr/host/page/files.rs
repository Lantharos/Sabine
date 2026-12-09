use std::path::PathBuf;

use rfd::AsyncFileDialog;
use serde::Deserialize;

use super::BridgeRequest;
use crate::osr::host::events::bridge_response_line;
use crate::osr::host::native::OsrNativeHost;
#[cfg(target_os = "linux")]
use crate::osr::host::ui::dialogs::file::within_reach;
#[cfg(target_os = "linux")]
use crate::osr::protocol::FileDialogMode;

#[derive(Deserialize)]
struct ChooseFolder {
    title: Option<String>,
    from: Option<PathBuf>,
}

impl OsrNativeHost {
    /// Shows the desktop's folder chooser attached to this window and answers
    /// with the chosen folder, within a confined app's reach, or `null`.
    pub(super) fn answer_choose_folder(&mut self, request: &BridgeRequest) {
        let options = match serde_json::from_str::<ChooseFolder>(request.payload) {
            Ok(options) => options,
            Err(error) => {
                return self.send_bridge_response(
                    request.browser_id,
                    request.request_id,
                    Err(error.to_string()),
                );
            }
        };
        let Some(writer) = self.control_writer.clone() else {
            return;
        };
        let mut dialog = AsyncFileDialog::new();
        if let Some(window) = &self.window {
            dialog = dialog.set_parent(window.as_ref());
        }
        if let Some(title) = options.title {
            dialog = dialog.set_title(title);
        }
        if let Some(from) = options.from.filter(|from| from.is_dir()) {
            dialog = dialog.set_directory(from);
        }
        let browser_id = request.browser_id.to_string();
        let request_id = request.request_id.to_string();
        std::thread::spawn(move || {
            let chosen =
                pollster::block_on(dialog.pick_folder()).map(|folder| folder.path().to_path_buf());
            #[cfg(target_os = "linux")]
            let chosen = chosen.and_then(|folder| {
                within_reach(vec![folder], FileDialogMode::OpenFolder)
                    .into_iter()
                    .next()
            });
            let answer = serde_json::to_value(chosen).map_err(|error| error.to_string());
            let _ = writer.send(bridge_response_line(&browser_id, &request_id, answer));
        });
    }
}
