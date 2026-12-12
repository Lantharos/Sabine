//! The update commands every page of the app can call.

use serde::Serialize;

use super::AppUpdates;
use crate::{CommandError, CommandResponse, CommandResult, SabineProcessHandle, SabineWindow};

fn json(value: impl Serialize) -> CommandResult {
    serde_json::to_value(value)
        .map(CommandResponse::json)
        .map_err(|error| CommandError::new(error.to_string()))
}

/// Runs `work` away from the bridge's threads, since it waits on the network.
async fn blocking<T: Serialize + Send + 'static>(
    work: impl FnOnce() -> crate::SabineResult<T> + Send + 'static,
) -> CommandResult {
    let answer = sabine_platform::async_runtime()
        .spawn_blocking(work)
        .await
        .map_err(|error| CommandError::new(error.to_string()))?;
    json(answer.map_err(|error| CommandError::new(error.to_string()))?)
}

impl SabineWindow {
    pub(crate) fn update_commands(
        self,
        updates: &AppUpdates,
        handle: &SabineProcessHandle,
    ) -> Self {
        let state = updates.clone();
        let check = updates.clone();
        let download = updates.clone();
        let install = handle.clone();
        self.bridge_handler("sabine.updates.state", move |_| json(state.state()))
            .bridge_handler_async("sabine.updates.check", move |_| {
                let updates = check.clone();
                blocking(move || updates.check())
            })
            .bridge_handler_async("sabine.updates.download", move |_| {
                let updates = download.clone();
                blocking(move || updates.download())
            })
            .bridge_handler("sabine.updates.install", move |_| {
                install
                    .install_update()
                    .map_err(|error| CommandError::new(error.to_string()))?;
                json(())
            })
    }
}
