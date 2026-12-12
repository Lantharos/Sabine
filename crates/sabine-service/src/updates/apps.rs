use std::path::{Path, PathBuf};

use sabine_runtime::DownloadProgress;
use serde::{Deserialize, Serialize};

use crate::app::registry::{RegistryLock, SabineService};
use crate::download::{download_artifact, verify_sha256};
use crate::schelf::{Trust, Withdrawal, update_download_url};
use crate::types::{
    AppArtifact, AppArtifactKind, AppInstallMode, AppReleaseManifest, AppUpdateSource,
    AppUpdateStatus, PendingAppUpdate, SabineVersion, ServiceError, ServiceResult, is_https_url,
    safe_relative_path, unix_timestamp, update_artifact_target, update_manifest_url,
    version_is_newer,
};
use crate::{release_is_soaked, verify_app_release};

use super::installers::{self, artifact_extension, install_archive, pending_path};
use super::packages::run_package_installer;

/// What an app update does when it needs a newer Sabine than the installed one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SystemUpdates {
    /// Install it and restart the daemon on it, outside the daemon.
    Install,
    /// Report it, for the daemon to hand over to.
    Report,
}

/// A newer release of an app, found but not downloaded yet.
#[derive(Clone, Debug)]
pub struct AppUpdateOffer {
    pub version: String,
    pub notes: Option<String>,
    pub published_at: String,
    pub(crate) requires_sabine: SabineVersion,
    pub(crate) artifact: AppArtifact,
}

impl AppUpdateOffer {
    pub(super) fn new(release: &AppReleaseManifest, artifact: &AppArtifact) -> Self {
        Self {
            version: release.version.clone(),
            notes: release.notes.clone(),
            published_at: release.published_at.clone(),
            requires_sabine: release.requires_sabine,
            artifact: artifact.clone(),
        }
    }

    pub(super) fn downloaded(&self) -> DownloadedUpdate {
        DownloadedUpdate {
            version: self.version.clone(),
            notes: self.notes.clone(),
            published_at: self.published_at.clone(),
        }
    }
}

/// What looking for a newer release of an app found.
pub enum AppUpdateCheck {
    Available(AppUpdateOffer),
    Unavailable(AppUpdateStatus),
}

/// A release that is downloaded and waits for the app to install it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DownloadedUpdate {
    pub version: String,
    pub notes: Option<String>,
    pub published_at: String,
}

impl SabineService {
    pub fn update_app(&self, id: &str) -> ServiceResult<AppUpdateStatus> {
        self.update_app_with_soak(id, false)
    }

    /// Updates `id`, after its soak period when `require_soak`. Without it the
    /// update also installs the Sabine it needs.
    pub fn update_app_with_soak(
        &self,
        id: &str,
        require_soak: bool,
    ) -> ServiceResult<AppUpdateStatus> {
        let system = if require_soak {
            SystemUpdates::Report
        } else {
            SystemUpdates::Install
        };
        self.update_app_as(id, require_soak, system)
    }

    pub(super) fn update_app_as(
        &self,
        id: &str,
        require_soak: bool,
        system_updates: SystemUpdates,
    ) -> ServiceResult<AppUpdateStatus> {
        match self.find_app_update(id, require_soak, system_updates)? {
            AppUpdateCheck::Available(offer) => self.download_app_update(id, &offer, |_| {}),
            AppUpdateCheck::Unavailable(status) => Ok(status),
        }
    }

    /// Looks for a release of `id` newer than the installed one, which its
    /// running copy can offer once it has soaked.
    pub fn check_app_update(&self, id: &str) -> ServiceResult<AppUpdateCheck> {
        self.find_app_update(id, true, SystemUpdates::Report)
    }

    pub(super) fn find_app_update(
        &self,
        id: &str,
        require_soak: bool,
        system_updates: SystemUpdates,
    ) -> ServiceResult<AppUpdateCheck> {
        let unavailable = |status| Ok(AppUpdateCheck::Unavailable(status));
        let app = self.app(id)?;
        let update = app
            .manifest
            .update
            .as_ref()
            .ok_or_else(|| ServiceError::Update("app has no update source".to_string()))?;
        if update.install_mode == AppInstallMode::Store {
            return unavailable(AppUpdateStatus::StoreManaged);
        }
        let schelf = (update.source == AppUpdateSource::Schelf).then(|| Trust::new(&self.root));
        let release =
            match fetch_release(&update_manifest_url(&update.source, id, &update.channel)?) {
                Err(ServiceError::Gone(_)) if schelf.is_some() => {
                    Withdrawal::of(&self.root, id).record(unix_timestamp())?;
                    return unavailable(AppUpdateStatus::Withdrawn);
                }
                release => release?,
            };
        if schelf.is_some() {
            Withdrawal::of(&self.root, id).clear()?;
        }
        match &schelf {
            Some(trust) => trust.verify_feed(&release)?,
            None => verify_app_release(&release, &update.public_key)?,
        }
        validate_release(&release, id, &update.channel)?;
        if !version_is_newer(&release.version, &app.manifest.version) {
            return unavailable(AppUpdateStatus::Current);
        }
        let reached = match &schelf {
            Some(trust) => trust.in_rollout(release.rollout),
            None => release_is_soaked(&release.published_at),
        };
        if require_soak && !reached {
            return unavailable(AppUpdateStatus::Deferred {
                version: release.version,
            });
        }
        if schelf.is_some() {
            self.refuse_blocked_release(id, &release.version)?;
        }
        let system = crate::install::installed_system_compatibility();
        let installed = SabineVersion {
            major: system.major,
            build: system.build,
        };
        if release.requires_sabine > installed {
            if system_updates == SystemUpdates::Report {
                return unavailable(AppUpdateStatus::RequiresSystem {
                    app_version: release.version,
                    sabine: release.requires_sabine,
                });
            }
            crate::install::install_required_system_update(release.requires_sabine, id).map_err(
                |missing| {
                    ServiceError::Update(
                        missing.notice(&app.manifest.name, release.requires_sabine),
                    )
                },
            )?;
        }
        let system = crate::install::installed_system_compatibility();
        if !system.accepts(release.requires_sabine) {
            return Err(ServiceError::Update(format!(
                "app update {} requires Sabine {}, installed system is {}.{}",
                release.version,
                release.requires_sabine.label(),
                system.major,
                system.build
            )));
        }
        let target = update_artifact_target(update.install_mode, update.package_kind);
        let artifact = release
            .artifacts
            .get(&target)
            .ok_or_else(|| ServiceError::Update(format!("release has no artifact for {target}")))?;
        validate_artifact(artifact)?;
        Ok(AppUpdateCheck::Available(AppUpdateOffer::new(
            &release, artifact,
        )))
    }

    /// Downloads `offer`: an archive installs beside the running version, and
    /// a package waits for the app to install it.
    pub fn download_app_update(
        &self,
        id: &str,
        offer: &AppUpdateOffer,
        progress: impl FnMut(DownloadProgress),
    ) -> ServiceResult<AppUpdateStatus> {
        let _update_lock = self.app_update_lock(id)?;
        let app = self.app(id)?;
        let update = app
            .manifest
            .update
            .as_ref()
            .ok_or_else(|| ServiceError::Update("app has no update source".to_string()))?;
        let artifact = &offer.artifact;
        let download = self.download_path(id, &offer.version, artifact.kind);
        let status = if update.install_mode == AppInstallMode::Managed
            && artifact.kind == AppArtifactKind::Archive
        {
            let executable = artifact.executable.clone().ok_or_else(|| {
                ServiceError::Update("managed update artifact has no executable".to_string())
            })?;
            self.install_managed_release(
                id,
                &offer.version,
                offer.requires_sabine,
                &executable,
                || {
                    download_verified(&download, artifact, progress)?;
                    Ok(download.clone())
                },
            )?;
            sabine_runtime::remove_file_if_present(&download)?;
            AppUpdateStatus::Installed {
                version: offer.version.clone(),
            }
        } else {
            download_verified(&download, artifact, progress)?;
            AppUpdateStatus::Staged(self.stage_update(id, offer, download)?)
        };
        sabine_runtime::write_json_atomic(&downloaded_path(&self.root, id), &offer.downloaded())?;
        Ok(status)
    }

    /// The release of `id` that is downloaded and newer than `running`.
    pub fn downloaded_app_update(
        &self,
        id: &str,
        running: &str,
    ) -> ServiceResult<Option<DownloadedUpdate>> {
        let Some(downloaded) = read_json::<DownloadedUpdate>(&downloaded_path(&self.root, id))?
        else {
            return Ok(None);
        };
        if !version_is_newer(&downloaded.version, running) {
            return Ok(None);
        }
        let installed = self.app(id)?.manifest.version;
        let ready = !version_is_newer(&downloaded.version, &installed)
            || self
                .pending_app_update_for(id, &installed)?
                .is_some_and(|pending| pending.version == downloaded.version);
        Ok(ready.then_some(downloaded))
    }

    pub fn pending_app_update(&self, id: &str) -> ServiceResult<Option<PendingAppUpdate>> {
        validate_app_id(id)?;
        let app = self.app(id)?;
        self.pending_app_update_for(id, &app.manifest.version)
    }

    fn pending_app_update_for(
        &self,
        id: &str,
        installed_version: &str,
    ) -> ServiceResult<Option<PendingAppUpdate>> {
        validate_app_id(id)?;
        let path = pending_path(&self.root, id);
        if !path.is_file() {
            return Ok(None);
        }
        let pending: PendingAppUpdate =
            serde_json::from_slice(&std::fs::read(&path)?).map_err(|error| {
                ServiceError::Decode {
                    path,
                    source: error,
                }
            })?;
        Ok(version_is_newer(&pending.version, installed_version).then_some(pending))
    }

    /// Runs the installer of the staged update. The installer goes without
    /// the app's update lock, since the app's own setup takes it.
    pub fn apply_pending_app_update(
        &self,
        id: &str,
        install_target: Option<&Path>,
    ) -> ServiceResult<bool> {
        let pending = {
            let _update_lock = self.app_update_lock(id)?;
            self.pending_app_update(id)?
        };
        let Some(pending) = pending else {
            return Ok(false);
        };
        run_package_installer(&pending, install_target)?;
        let _update_lock = self.app_update_lock(id)?;
        let path = pending_path(&self.root, id);
        if read_json::<PendingAppUpdate>(&path)?
            .is_some_and(|staged| staged.version == pending.version)
        {
            std::fs::remove_file(path)?;
        }
        sabine_runtime::remove_file_if_present(&pending.artifact)?;
        Ok(true)
    }

    pub(crate) fn app_update_lock(&self, id: &str) -> ServiceResult<sabine_runtime::FileLock> {
        validate_app_id(id)?;
        Ok(sabine_runtime::FileLock::acquire(
            &self.root.join("apps").join(id).join("update.lock"),
            std::time::Duration::from_secs(10),
            |_| {},
        )?)
    }

    fn download_path(&self, id: &str, version: &str, kind: AppArtifactKind) -> PathBuf {
        self.root
            .join("downloads")
            .join(id)
            .join(format!("{version}.{}", artifact_extension(kind)))
    }

    fn stage_update(
        &self,
        id: &str,
        offer: &AppUpdateOffer,
        artifact: PathBuf,
    ) -> ServiceResult<PendingAppUpdate> {
        let previous = self.pending_app_update(id)?;
        if let Some(previous) = &previous
            && previous.artifact != artifact
        {
            let _ = sabine_runtime::remove_file_if_present(&previous.artifact);
        }
        let staged_at = previous
            .filter(|pending| pending.version == offer.version && pending.staged_at > 0)
            .map_or_else(unix_timestamp, |pending| pending.staged_at);
        let pending = PendingAppUpdate {
            app_id: id.to_string(),
            version: offer.version.clone(),
            artifact,
            sha256: offer.artifact.sha256.clone(),
            kind: offer.artifact.kind,
            requires_elevation: offer.artifact.kind.requires_elevation(),
            staged_at,
            sabine: offer.requires_sabine,
        };
        sabine_runtime::write_json_atomic(&pending_path(&self.root, id), &pending)?;
        Ok(pending)
    }

    /// Installs an archive release beside the current version and makes it
    /// the one the app launches.
    fn install_managed_release(
        &self,
        id: &str,
        version: &str,
        sabine: SabineVersion,
        executable: &Path,
        archive: impl FnOnce() -> ServiceResult<PathBuf>,
    ) -> ServiceResult<()> {
        let release_dir = self
            .root
            .join("apps")
            .join(id)
            .join("releases")
            .join(version);
        if let Some(parent) = release_dir.parent() {
            sabine_runtime::recover_directory_installs(parent)?;
        }
        let installed_executable = release_dir.join(executable);
        if installers::validate_executable(&installed_executable).is_err() {
            install_archive(&archive()?, executable, &release_dir)?;
        }
        installers::validate_executable(&installed_executable)?;
        self.activate_managed_update(id, version, sabine, installed_executable.clone())?;
        #[cfg(target_os = "linux")]
        crate::app::succession::hand_over(id, &installed_executable);
        if let Some(releases) = release_dir.parent() {
            prune_old_managed_releases(releases, &release_dir, executable);
        }
        Ok(())
    }

    fn activate_managed_update(
        &self,
        id: &str,
        version: &str,
        sabine: SabineVersion,
        executable: PathBuf,
    ) -> ServiceResult<()> {
        let _lock = RegistryLock::acquire(&self.root)?;
        let mut registry = self.load_registry()?;
        let registered = registry
            .apps
            .get_mut(id)
            .ok_or_else(|| ServiceError::AppNotFound(id.to_string()))?;
        if !version_is_newer(version, &registered.manifest.version) {
            return Ok(());
        }
        registered.manifest.version = version.to_string();
        registered.manifest.sabine = sabine;
        registered.manifest.executable = executable;
        registered.updated_at = unix_timestamp();
        self.save_registry(&registry)
    }
}

fn validate_app_id(id: &str) -> ServiceResult<()> {
    if crate::valid_app_id(id) {
        Ok(())
    } else {
        Err(ServiceError::Update("invalid app identifier".to_string()))
    }
}

/// Downloads `artifact` to `path`, keeping a copy already there that matches
/// its checksum.
pub(super) fn download_verified(
    path: &Path,
    artifact: &AppArtifact,
    progress: impl FnMut(DownloadProgress),
) -> ServiceResult<()> {
    std::fs::create_dir_all(path.parent().expect("downloads have a folder"))?;
    if path.is_file() {
        if verify_sha256(path, &artifact.sha256).is_ok() {
            return Ok(());
        }
        std::fs::remove_file(path)?;
    }
    download_artifact(&update_download_url(&artifact.url), path, None, progress)?;
    verify_sha256(path, &artifact.sha256)
}

fn prune_old_managed_releases(releases: &Path, current: &Path, executable: &Path) {
    let Ok(entries) = std::fs::read_dir(releases) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == current
            || entry.file_name().to_string_lossy().starts_with('.')
            || !entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            continue;
        }
        let running =
            std::fs::File::open(path.join(executable)).is_ok_and(|file| file.try_lock().is_err());
        if !running {
            let _ = sabine_runtime::remove_path(&path);
        }
    }
}

pub(super) fn downloaded_path(root: &Path, id: &str) -> PathBuf {
    root.join("apps").join(id).join("downloaded-update.json")
}

pub(super) fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> ServiceResult<Option<T>> {
    match std::fs::read(path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|source| ServiceError::Decode {
                    path: path.to_path_buf(),
                    source,
                })
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn fetch_release(url: &str) -> ServiceResult<AppReleaseManifest> {
    if !is_https_url(url) {
        return Err(ServiceError::Update(
            "release manifest URL must use HTTPS".to_string(),
        ));
    }
    crate::download::fetch_manifest(url)
}

pub(super) fn validate_release(
    release: &AppReleaseManifest,
    id: &str,
    channel: &str,
) -> ServiceResult<()> {
    if release.schema != 1 {
        return Err(ServiceError::Update(format!(
            "unsupported release manifest schema {}",
            release.schema
        )));
    }
    if release.app_id != id {
        return Err(ServiceError::Update(format!(
            "release belongs to {} instead of {id}",
            release.app_id
        )));
    }
    if release.channel != channel {
        return Err(ServiceError::Update(format!(
            "release channel {} does not match {channel}",
            release.channel
        )));
    }
    Ok(())
}

pub(super) fn validate_artifact(artifact: &AppArtifact) -> ServiceResult<()> {
    if !is_https_url(&artifact.url) {
        return Err(ServiceError::Update(
            "artifact URL must use HTTPS".to_string(),
        ));
    }
    if artifact.sha256.len() != 64 || !artifact.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(ServiceError::Update(
            "artifact SHA-256 is invalid".to_string(),
        ));
    }
    if artifact
        .executable
        .as_deref()
        .is_some_and(|path| !safe_relative_path(path))
    {
        return Err(ServiceError::Update(
            "artifact executable path is unsafe".to_string(),
        ));
    }
    Ok(())
}
