#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
compile_error!("Sabine requires Apple Silicon on macOS");

mod diagnostics;
mod digest;
mod discovery;
mod download;
mod error;
mod files;
mod install;
#[cfg(unix)]
pub mod instance;
mod lease;
mod process;
mod types;
#[cfg(windows)]
pub use install::sandbox_windows::prepare_sandbox_access;

pub const MIN_CEF_MAJOR: u32 = 154;

/// Older runtimes hand Linux windows empty shared textures on NVIDIA
/// (chromiumembedded/cef#4237), so they paint in software instead.
#[cfg(target_os = "linux")]
pub const MIN_LINUX_SHARED_TEXTURE_CEF: [u32; 3] = [156, 0, 3];

/// Older runtimes reject AMD DCC auxiliary pixmap planes on Linux
/// (chromiumembedded/cef#4354), so Sabine passes `AMD_DEBUG=nodcc` until the
/// runtime carries the backport.
#[cfg(target_os = "linux")]
pub const MIN_LINUX_AMD_DCC_CEF: [u32; 3] = [160, 0, 0];

pub use digest::{Fingerprint, hex, random_hex, sha256_file};
#[cfg(windows)]
pub use discovery::paths::program_files;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use discovery::paths::runtime_execution_path;
#[cfg(target_os = "linux")]
pub use discovery::paths::{config_home, data_home};
pub use discovery::paths::{
    home_dir, path_in_root, sabine_data_dir, system_dir, system_runtime_path, user_runtime_path,
};
pub use discovery::resolve::resolve_runtime;
pub use download::download_to;
pub use download::http::{fetch_bytes, fetch_bytes_once};
pub use download::transfer::DownloadProgress;
pub use error::RuntimeError;
pub use files::{
    FileLock, copy_directory, make_executable, remove_directory_if_present, remove_file_if_present,
    remove_path, replace_file, sync_directory, unique_temp_path, write_file_atomic,
    write_if_changed, write_json_atomic,
};
pub use install::archive::extract_archive;
pub use install::directory::{install_directory, recover_directory_installs};
pub use install::links::assets::prepare_runtime_assets;
pub use install::links::installer::listed_runtime_links;
#[cfg(windows)]
pub use install::links::installer::{link_bundled_runtimes, list_runtime_links};
pub use install::payload::copy_runtime_payload;
pub use install::progress_log::ProgressLog;
pub use install::system::install_system_runtime;
pub use install::{
    install_user_runtime_with_progress, prune_user_runtimes, quarantine_user_runtime,
    remove_user_runtime_version, update_user_runtime_with_progress,
};
pub use lease::RuntimeLease;
pub use process::{
    ProcessIdentity, background_command, configure_background_command, find_program, process_alive,
    wait_for_exit,
};
pub use types::{
    RuntimeConfig, RuntimeInfo, RuntimeInstallProgress, RuntimeLocation, RuntimeMode,
    RuntimeRemoval, RuntimeUpdate,
};

pub use diagnostics::{capture_diagnostics, diagnostic_path, record_diagnostic, report_error};
pub use discovery::detect::detect_runtime;

pub fn runtime_version_at_least(runtime_dir: &std::path::Path, minimum: &[u32]) -> bool {
    discovery::version::version_sort_key(&discovery::version::detect_version(runtime_dir))
        .as_slice()
        >= minimum
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_checks_use_major_version() {
        assert!(crate::discovery::version::version_satisfies(
            &format!("{MIN_CEF_MAJOR}.0.14+gabc+chromium-{MIN_CEF_MAJOR}.0.7727.138"),
            MIN_CEF_MAJOR
        ));
        assert!(!crate::discovery::version::version_satisfies(
            "101.0.18+gabc+chromium-101.0.4951.67",
            MIN_CEF_MAJOR
        ));
    }
}
