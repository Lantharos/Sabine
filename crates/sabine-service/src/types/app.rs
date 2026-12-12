use serde::{Deserialize, Serialize};

use std::path::PathBuf;

use super::{
    AppArtifactKind, AppInstallMode, AppUpdateConfig, AppUpdateSource, SabineVersion, ServiceError,
    ServiceResult, SystemRequirement, stable_channel, valid_app_id, valid_version,
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AppManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub executable: PathBuf,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub update: Option<AppUpdateConfig>,
    #[serde(default)]
    pub sabine: SabineVersion,
}

impl AppManifest {
    pub fn validate(&self) -> ServiceResult<()> {
        if !valid_app_id(&self.id) {
            return Err(ServiceError::InvalidManifest(
                "id must contain only letters, digits, dots, hyphens, and underscores".to_string(),
            ));
        }
        if self.name.trim().is_empty() {
            return Err(ServiceError::InvalidManifest(
                "name is required".to_string(),
            ));
        }
        if !valid_version(&self.version) {
            return Err(ServiceError::InvalidManifest(
                "version must be a semantic version".to_string(),
            ));
        }
        if self.executable.as_os_str().is_empty() {
            return Err(ServiceError::InvalidManifest(
                "executable is required".to_string(),
            ));
        }
        if let Some(update) = &self.update {
            update_manifest_url(&update.source, &self.id, &update.channel)?;
            if !update.follows_schelf() && update.public_key.trim().is_empty() {
                return Err(ServiceError::InvalidManifest(
                    "updates require an Ed25519 public key".to_string(),
                ));
            }
            if update.install_mode == AppInstallMode::Package && update.package_kind.is_none() {
                return Err(ServiceError::InvalidManifest(
                    "package updates require the installed package kind".to_string(),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RegisteredApp {
    #[serde(flatten)]
    pub manifest: AppManifest,
    pub registered_at: u64,
    pub updated_at: u64,
    /// When Sabine first found the app's executable gone, cleared once it is back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_since: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AppReleaseManifest {
    #[serde(default = "release_schema")]
    pub schema: u32,
    pub app_id: String,
    pub version: String,
    #[serde(default = "stable_channel")]
    pub channel: String,
    pub published_at: String,
    #[serde(default)]
    pub requires_sabine: SabineVersion,
    pub artifacts: std::collections::BTreeMap<String, AppArtifact>,
    /// What changed in this release, for the app to show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// The share of installations offered this release, in percent; all of
    /// them when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollout: Option<u8>,
    /// The id of the key that signed the manifest, for sources with several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default)]
    pub signature: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AppArtifact {
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub kind: AppArtifactKind,
    #[serde(default)]
    pub executable: Option<PathBuf>,
}

pub const APPIMAGE_PROGRAM_ENV: &str = "SABINE_APPIMAGE_PROGRAM";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PendingAppUpdate {
    pub app_id: String,
    pub version: String,
    pub artifact: PathBuf,
    pub sha256: String,
    pub kind: AppArtifactKind,
    pub requires_elevation: bool,
    #[serde(default)]
    pub staged_at: u64,
    #[serde(default)]
    pub sabine: SabineVersion,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppUpdateStatus {
    Current,
    Deferred {
        version: String,
    },
    RequiresSystem {
        app_version: String,
        sabine: SabineVersion,
    },
    Installed {
        version: String,
    },
    /// Downloaded, for the app to install when it chooses.
    Staged(PendingAppUpdate),
    StoreManaged,
    /// Its publisher deleted it from schelf.store, which no longer offers it
    /// updates. It keeps running.
    Withdrawn,
}

#[derive(Clone, Debug)]
pub struct MaintenanceReport {
    pub runtime: Option<sabine_runtime::RuntimeInfo>,
    pub pruned_runtimes: usize,
    pub registered_apps: usize,
    pub updating_apps: usize,
    pub updated_apps: Vec<String>,
    pub pending_apps: Vec<String>,
    pub update_failures: Vec<String>,
    pub incompatible_apps: Vec<String>,
    pub required_system_update: Option<SystemRequirement>,
}

fn release_schema() -> u32 {
    1
}

/// Where the app's release manifest is published, for its update source and
/// channel.
pub fn update_manifest_url(
    source: &AppUpdateSource,
    app_id: &str,
    channel: &str,
) -> ServiceResult<String> {
    source
        .validate(channel)
        .map_err(ServiceError::InvalidManifest)?;
    Ok(match source {
        AppUpdateSource::Github { repository } => {
            format!("https://github.com/{repository}/releases/latest/download/sabine-update.json")
        }
        AppUpdateSource::Http { url } => url.clone(),
        AppUpdateSource::Schelf => crate::schelf::feed_url(app_id, channel),
    })
}
