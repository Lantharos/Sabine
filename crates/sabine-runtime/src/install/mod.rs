pub(crate) mod archive;
pub(crate) mod directory;
pub(crate) mod links;
pub(crate) mod payload;
pub(crate) mod progress_log;
#[cfg(windows)]
pub(crate) mod sandbox_windows;
#[cfg(target_os = "linux")]
mod strip;
pub(crate) mod system;

use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

use crate::FileLock;
use crate::discovery::detect::is_runtime_dir;
use crate::discovery::host::runtime_is_valid;
use crate::discovery::paths::user_runtime_path;
use crate::discovery::resolve::resolve_runtime;
use crate::discovery::version::{detect_version, runtime_sort_key};
use crate::download::index::latest_install_plan;
use crate::download::{download_file, first_extracted_runtime_dir, verify_with_progress};
use crate::error::RuntimeError;
use crate::lease::{runtime_is_leased, runtime_lease_holders, runtime_mutation_lock};
use crate::types::{
    RuntimeConfig, RuntimeInfo, RuntimeInstallProgress, RuntimeInstallStep, RuntimeLocation,
    RuntimeRemoval, RuntimeUpdate,
};

const INSTALL_LOCK_TIMEOUT: Duration = Duration::from_secs(600);
const INSTALL_LOCK_WAIT_HEARTBEAT: Duration = Duration::from_secs(3);

/// Makes sure a compatible runtime is installed, downloading the newest
/// stable CEF build when none is.
pub fn install_user_runtime_with_progress(
    config: &RuntimeConfig,
    progress: impl FnMut(RuntimeInstallProgress),
) -> Result<RuntimeInfo, RuntimeError> {
    install_user_runtime_inner(config, progress, false).map(|update| update.runtime)
}

/// Makes sure the newest stable CEF build is installed, downloading it when
/// it isn't.
pub fn update_user_runtime_with_progress(
    config: &RuntimeConfig,
    progress: impl FnMut(RuntimeInstallProgress),
) -> Result<RuntimeUpdate, RuntimeError> {
    install_user_runtime_inner(config, progress, true)
}

fn install_user_runtime_inner(
    config: &RuntimeConfig,
    mut progress: impl FnMut(RuntimeInstallProgress),
    require_latest: bool,
) -> Result<RuntimeUpdate, RuntimeError> {
    if !config.allow_user_install {
        return Err(RuntimeError::DownloadsDisabled);
    }
    std::fs::create_dir_all(user_runtime_path())?;
    let _lock = RuntimeInstallLock::acquire(&mut progress)?;
    if !require_latest && let Ok(runtime) = resolve_runtime(config) {
        return Ok(already_installed(runtime, &mut progress));
    }
    progress(RuntimeInstallProgress::new(
        RuntimeInstallStep::Preparing,
        Some(0.02),
        "Preparing runtime",
    ));
    let plan = latest_install_plan()?;
    let unusable_marker = plan.install_dir.join(".sabine-unusable");
    if unusable_marker.is_file() {
        if let Ok(runtime) = resolve_runtime(config) {
            return Ok(already_installed(runtime, &mut progress));
        }
        let reason = std::fs::read_to_string(&unusable_marker)
            .unwrap_or_else(|_| "the runtime failed its health probe".to_string());
        return Err(RuntimeError::InstallationFailed(format!(
            "CEF runtime {} is quarantined at {}: {}",
            plan.version,
            plan.install_dir.display(),
            reason.trim()
        )));
    }
    if runtime_is_valid(&plan.install_dir) && detect_version(&plan.install_dir) == plan.version {
        let runtime = RuntimeInfo {
            version: plan.version,
            location: RuntimeLocation::UserLocal(plan.install_dir),
            verified: true,
        };
        return Ok(already_installed(runtime, &mut progress));
    }

    let work_dir = user_runtime_path().join(".installing");
    std::fs::create_dir_all(&work_dir)?;
    cleanup_install_work_dir(&work_dir, &plan.archive_name)?;

    let archive_path = work_dir.join(&plan.archive_name);
    let mut archive_ready = false;
    if archive_path
        .metadata()
        .is_ok_and(|metadata| metadata.len() >= plan.archive_size)
    {
        progress(RuntimeInstallProgress::new(
            RuntimeInstallStep::Verifying,
            Some(0.70),
            "Checking downloaded runtime archive",
        ));
        match verify_with_progress(&archive_path, plan.archive_size, &plan.sha1, &mut progress) {
            Ok(()) => archive_ready = true,
            Err(_) => {
                progress(RuntimeInstallProgress::new(
                    RuntimeInstallStep::Downloading,
                    Some(0.05),
                    "Downloaded archive failed verification; re-downloading",
                ));
                let _ = std::fs::remove_file(&archive_path);
            }
        }
    }
    if archive_ready {
        progress(RuntimeInstallProgress::new(
            RuntimeInstallStep::Verifying,
            Some(0.72),
            "Resuming with downloaded runtime archive",
        ));
    } else {
        download_file(&plan.url, &archive_path, plan.archive_size, &mut progress)?;
        progress(RuntimeInstallProgress::new(
            RuntimeInstallStep::Verifying,
            Some(0.72),
            "Verifying runtime",
        ));
        verify_with_progress(&archive_path, plan.archive_size, &plan.sha1, &mut progress)?;
    }
    progress(RuntimeInstallProgress::new(
        RuntimeInstallStep::Extracting,
        Some(0.78),
        "Extracting runtime",
    ));
    let extracted = work_dir.join("extracted");
    extract_archive_with_progress(&archive_path, &extracted, &mut progress)?;

    let extracted = first_extracted_runtime_dir(&extracted).ok_or_else(|| {
        RuntimeError::InstallationFailed("download did not contain a runtime directory".to_string())
    })?;
    #[cfg(target_os = "linux")]
    strip::strip_runtime_binaries(&extracted)?;
    links::locales::link_locale_packs(&extracted)?;
    #[cfg(windows)]
    crate::remove_file_if_present(&extracted.join("Release").join("bootstrapc.exe"))?;
    std::fs::write(extracted.join(".sabine-version"), &plan.version)?;
    crate::prepare_runtime_assets(&extracted)?;
    if !runtime_is_valid(&extracted) {
        return Err(RuntimeError::InstallationFailed(format!(
            "extracted CEF archive at {} is missing its platform binary, ICU data, resource pack, or locales",
            extracted.display()
        )));
    }
    let _mutation = runtime_mutation_lock()?;
    if plan.install_dir.exists() && runtime_is_leased(&plan.install_dir)? {
        return Err(RuntimeError::InstallationFailed(
            "Close applications using this runtime before repairing it".to_string(),
        ));
    }
    progress(RuntimeInstallProgress::new(
        RuntimeInstallStep::Installing,
        Some(0.96),
        "Installing runtime",
    ));
    crate::install_directory(&extracted, &plan.install_dir)?;
    let _ = std::fs::remove_dir_all(&work_dir);
    progress(RuntimeInstallProgress::new(
        RuntimeInstallStep::Complete,
        Some(1.0),
        "Runtime ready",
    ));

    Ok(RuntimeUpdate {
        runtime: RuntimeInfo {
            version: plan.version,
            location: RuntimeLocation::UserLocal(plan.install_dir),
            verified: true,
        },
        installed: true,
    })
}

fn already_installed(
    runtime: RuntimeInfo,
    progress: &mut impl FnMut(RuntimeInstallProgress),
) -> RuntimeUpdate {
    progress(RuntimeInstallProgress::new(
        RuntimeInstallStep::Complete,
        Some(1.0),
        "Runtime ready",
    ));
    RuntimeUpdate {
        runtime,
        installed: false,
    }
}

pub fn quarantine_user_runtime(runtime: &RuntimeInfo, reason: &str) -> Result<bool, RuntimeError> {
    let RuntimeLocation::UserLocal(path) = &runtime.location else {
        return Ok(false);
    };
    crate::write_file_atomic(
        &path.join(".sabine-unusable"),
        format!("{reason}\n").as_bytes(),
    )?;
    Ok(true)
}

fn cleanup_install_work_dir(work_dir: &Path, keep_archive_name: &str) -> Result<(), RuntimeError> {
    if !work_dir.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(work_dir)? {
        let path = entry?.path();
        let keep = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == keep_archive_name);
        if keep {
            continue;
        }
        if path.is_dir() {
            std::fs::remove_dir_all(&path)?;
        } else {
            std::fs::remove_file(&path)?;
        }
    }
    Ok(())
}

fn extract_archive_with_progress(
    archive: &std::path::Path,
    destination: &std::path::Path,
    progress: &mut impl FnMut(RuntimeInstallProgress),
) -> Result<(), RuntimeError> {
    let archive = archive.to_path_buf();
    let destination = destination.to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = thread::spawn(move || {
        let result = archive::extract_archive(&archive, &destination).map_err(RuntimeError::from);
        let _ = tx.send(());
        result
    });

    let mut fraction = 0.78_f32;
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(()) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                fraction = (fraction + 0.008).min(0.92);
                progress(RuntimeInstallProgress::new(
                    RuntimeInstallStep::Extracting,
                    Some(fraction),
                    "Extracting runtime",
                ));
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    worker.join().unwrap_or_else(|_| {
        Err(RuntimeError::InstallationFailed(
            "runtime extraction worker failed".to_string(),
        ))
    })?;
    progress(RuntimeInstallProgress::new(
        RuntimeInstallStep::Extracting,
        Some(0.93),
        "Extracting runtime",
    ));
    Ok(())
}

pub fn prune_user_runtimes(keep_latest: usize) -> Result<usize, RuntimeError> {
    std::fs::create_dir_all(user_runtime_path())?;
    let _lock = RuntimeInstallLock::acquire(|_| {})?;
    let _mutation = runtime_mutation_lock()?;
    let mut runtimes = std::fs::read_dir(user_runtime_path())?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && runtime_is_valid(path))
        .collect::<Vec<_>>();
    runtimes.sort_by_key(|path| std::cmp::Reverse(runtime_sort_key(path)));

    let mut removed = 0;
    for path in runtimes.into_iter().skip(keep_latest.max(1)) {
        if runtime_is_leased(&path)? {
            continue;
        }
        remove_runtime_and_execution_cache(&path)?;
        removed += 1;
    }
    Ok(removed)
}

pub fn remove_user_runtime_version(version: &str) -> Result<RuntimeRemoval, RuntimeError> {
    std::fs::create_dir_all(user_runtime_path())?;
    let _lock = RuntimeInstallLock::acquire(|_| {})?;
    let _mutation = runtime_mutation_lock()?;
    let mut found = false;
    let mut holders = Vec::new();
    for path in std::fs::read_dir(user_runtime_path())?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && is_runtime_dir(path))
        .filter(|path| detect_version(path) == version)
    {
        found = true;
        let running = runtime_lease_holders(&path)?;
        if running.is_empty() {
            remove_runtime_and_execution_cache(&path)?;
        } else {
            holders.extend(running);
        }
    }
    Ok(match (found, holders.is_empty()) {
        (false, _) => RuntimeRemoval::NotFound,
        (true, true) => RuntimeRemoval::Removed,
        (true, false) => RuntimeRemoval::InUse(holders),
    })
}

struct RuntimeInstallLock {
    _lock: FileLock,
}

impl RuntimeInstallLock {
    fn acquire(mut progress: impl FnMut(RuntimeInstallProgress)) -> Result<Self, RuntimeError> {
        let mut last_heartbeat = Instant::now()
            .checked_sub(INSTALL_LOCK_WAIT_HEARTBEAT)
            .unwrap_or_else(Instant::now);
        let lock = FileLock::acquire(
            &user_runtime_path().join(".install.lock"),
            INSTALL_LOCK_TIMEOUT,
            |elapsed| {
                if last_heartbeat.elapsed() >= INSTALL_LOCK_WAIT_HEARTBEAT {
                    progress(RuntimeInstallProgress::new(
                        RuntimeInstallStep::Preparing,
                        None,
                        format!(
                            "Waiting for another Sabine runtime operation ({}s)",
                            elapsed.as_secs()
                        ),
                    ));
                    last_heartbeat = Instant::now();
                }
            },
        )?;
        let _mutation = runtime_mutation_lock()?;
        crate::recover_directory_installs(&user_runtime_path())?;
        Ok(Self { _lock: lock })
    }
}

fn remove_runtime_and_execution_cache(path: &Path) -> std::io::Result<()> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let cache = crate::runtime_execution_path(path)?;
        if cache.is_dir() {
            std::fs::remove_dir_all(cache)?;
        }
    }
    std::fs::remove_dir_all(path)
}
