// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// Stop the verified daemon before removing its binaries. A running Windows
// uninstaller must move itself outside that directory before deleting it.

mod apps;
mod guid;
#[cfg(feature = "dialog")]
mod prompt;
#[cfg(target_os = "windows")]
mod running;
#[cfg(target_os = "windows")]
mod windows;

pub use guid::installer_guid;
#[cfg(feature = "dialog")]
pub use prompt::uninstall_with_prompt;

use crate::{SabineService, ServiceError, ServiceResult};
use sabine_runtime::{remove_path, sabine_data_dir};
use std::time::Duration;

pub fn uninstall_system(purge: bool) -> ServiceResult<bool> {
    let root = sabine_data_dir();
    let lock = sabine_runtime::FileLock::acquire(
        &root.join("manual-update.lock"),
        Duration::from_secs(600),
        |_| {},
    )?;
    let apps = SabineService::default().apps()?;
    if !apps.is_empty() {
        return Err(ServiceError::Update(format!(
            "uninstall these apps before removing their shared Sabine runtime: {}",
            apps.iter()
                .map(|app| app.manifest.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    crate::set_login_autostart(false)?;
    crate::lifecycle::stop_daemon()?;
    #[cfg(target_os = "linux")]
    crate::identity::remove_for_user()?;
    for runtime in sabine_runtime::detect_runtime(&Default::default()) {
        if matches!(
            runtime.location,
            sabine_runtime::RuntimeLocation::UserLocal(_)
        ) && let sabine_runtime::RuntimeRemoval::InUse(_) =
            sabine_runtime::remove_user_runtime_version(&runtime.version)?
        {
            return Err(ServiceError::Update(format!(
                "CEF {} is in use; close Sabine apps and retry",
                runtime.version
            )));
        }
    }
    let removed = if purge {
        root.clone()
    } else {
        root.join("bin")
    };
    let current_exe = std::env::current_exe()?;
    #[cfg(windows)]
    let removed_self = crate::windows_registry::path_within(&current_exe, &removed);
    #[cfg(not(windows))]
    let removed_self = current_exe.starts_with(&removed)
        || matches!(
            (current_exe.canonicalize(), removed.canonicalize()),
            (Ok(exe), Ok(root)) if exe.starts_with(&root)
        );
    if removed_self {
        self_replace::self_delete_outside_path(&removed)?;
    }
    if purge {
        drop(lock);
        remove_path(&crate::app::data::browser_profiles_root())?;
        remove_path(&root)?;
    } else {
        for path in [
            removed,
            root.join("downloads/system"),
            root.join("executions"),
        ] {
            remove_path(&path)?;
        }
    }
    Ok(removed_self)
}
