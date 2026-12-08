use sabine_runtime::{RuntimeConfig, RuntimeInfo, RuntimeMode, resolve_runtime};

use crate::window::config::SabineWindowConfig;
use crate::{SabineError, SabineResult};

/// Finds the Chromium the app ships with. Nothing here touches the Sabine
/// installed on the computer.
pub(crate) fn prepare(config: &SabineWindowConfig) -> SabineResult<RuntimeInfo> {
    bundled_runtime(config)
}

pub(crate) fn bundled_runtime(config: &SabineWindowConfig) -> SabineResult<RuntimeInfo> {
    let missing = || SabineError::CreationFailed {
        message: "The Chromium this app ships with is missing. Reinstall the app to repair it."
            .to_string(),
    };
    let bundled_dir = config.runtime.bundled_dir.clone().ok_or_else(missing)?;
    resolve_runtime(&RuntimeConfig {
        mode: RuntimeMode::Bundled,
        allow_user_install: false,
        allow_bundled: true,
        bundled_dir: Some(bundled_dir),
    })
    .map_err(|_| missing())
}
