use std::path::{Path, PathBuf};

use sabine_runtime::DownloadProgress;

use crate::types::{
    AppInstallMode, AppUpdateConfig, AppUpdateSource, PendingAppUpdate, ServiceError,
    ServiceResult, unix_timestamp, update_artifact_target, version_is_newer,
};
use crate::{release_is_soaked, verify_app_release};

use super::apps::{
    AppUpdateOffer, DownloadedUpdate, download_verified, fetch_release, read_json,
    validate_artifact, validate_release,
};
use super::installers::artifact_extension;
use super::packages::run_package_installer;

/// The updates of an app that carries its own Chromium and never registers
/// with Sabine. They live in the app's cache folder, so no Sabine on the
/// computer ever touches them.
pub struct StandaloneUpdates {
    root: PathBuf,
    id: String,
    version: String,
    update: AppUpdateConfig,
}

impl StandaloneUpdates {
    /// The updates of a standalone app installed from one of its packages.
    /// An archive has no installer to update it with, and a store updates
    /// the apps it installed itself.
    pub fn new(id: &str, version: &str, update: &AppUpdateConfig) -> Option<Self> {
        if update.install_mode != AppInstallMode::Package
            || update.source == AppUpdateSource::Schelf
        {
            return None;
        }
        Some(Self {
            root: dirs::cache_dir()?.join(id).join("updates"),
            id: id.to_string(),
            version: version.to_string(),
            update: update.clone(),
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn config(&self) -> &AppUpdateConfig {
        &self.update
    }

    pub fn pending_path(&self) -> PathBuf {
        self.root.join("pending-update.json")
    }

    /// The newest release once it has been out for a day, when it is newer
    /// than the running app.
    pub fn check(&self) -> ServiceResult<Option<AppUpdateOffer>> {
        let release = fetch_release(
            &self
                .update
                .source
                .manifest_url(&self.id, &self.update.channel)?,
        )?;
        verify_app_release(&release, &self.update.public_key)?;
        validate_release(&release, &self.id, &self.update.channel)?;
        if !version_is_newer(&release.version, &self.version)
            || !release_is_soaked(&release.published_at)
        {
            return Ok(None);
        }
        let target = update_artifact_target(self.update.install_mode, self.update.package_kind);
        let artifact = release
            .artifacts
            .get(&target)
            .ok_or_else(|| ServiceError::Update(format!("release has no artifact for {target}")))?;
        validate_artifact(artifact)?;
        Ok(Some(AppUpdateOffer::new(&release, artifact)))
    }

    /// Downloads `offer` for the app to install when it chooses.
    pub fn download(
        &self,
        offer: &AppUpdateOffer,
        progress: impl FnMut(DownloadProgress),
    ) -> ServiceResult<()> {
        let _lock = sabine_runtime::FileLock::acquire(
            &self.root.join("update.lock"),
            std::time::Duration::from_secs(10),
            |_| {},
        )?;
        let artifact = &offer.artifact;
        let path = self.root.join(format!(
            "{}.{}",
            offer.version,
            artifact_extension(artifact.kind)
        ));
        download_verified(&path, artifact, progress)?;
        if let Some(previous) = self.read_pending()?
            && previous.artifact != path
        {
            sabine_runtime::remove_file_if_present(&previous.artifact)?;
        }
        sabine_runtime::write_json_atomic(
            &self.pending_path(),
            &PendingAppUpdate {
                app_id: self.id.clone(),
                version: offer.version.clone(),
                artifact: path,
                sha256: artifact.sha256.clone(),
                kind: artifact.kind,
                requires_elevation: artifact.kind.requires_elevation(),
                staged_at: unix_timestamp(),
                sabine: offer.requires_sabine,
            },
        )?;
        sabine_runtime::write_json_atomic(&self.downloaded_path(), &offer.downloaded())?;
        Ok(())
    }

    /// The downloaded release that is newer than the running app.
    pub fn downloaded(&self) -> ServiceResult<Option<DownloadedUpdate>> {
        let pending = self.read_pending()?;
        let Some(pending) =
            pending.filter(|pending| version_is_newer(&pending.version, &self.version))
        else {
            return Ok(None);
        };
        Ok(read_json::<DownloadedUpdate>(&self.downloaded_path())?
            .filter(|downloaded| downloaded.version == pending.version))
    }

    fn downloaded_path(&self) -> PathBuf {
        self.root.join("downloaded-update.json")
    }

    fn read_pending(&self) -> ServiceResult<Option<PendingAppUpdate>> {
        read_json(&self.pending_path())
    }
}

/// Installs the standalone update staged at `pending` over the app at
/// `install_target`, from a process other than the app's.
pub fn apply_standalone_update(pending: &Path, install_target: &Path) -> ServiceResult<()> {
    let _lock = sabine_runtime::FileLock::acquire(
        &pending.with_file_name("update.lock"),
        std::time::Duration::from_secs(10),
        |_| {},
    )?;
    let update: PendingAppUpdate =
        serde_json::from_slice(&std::fs::read(pending)?).map_err(|source| {
            ServiceError::Decode {
                path: pending.to_path_buf(),
                source,
            }
        })?;
    run_package_installer(&update, Some(install_target))?;
    sabine_runtime::remove_file_if_present(pending)?;
    sabine_runtime::remove_file_if_present(&update.artifact)?;
    Ok(())
}
