use serde::{Deserialize, Serialize};

use std::path::PathBuf;

use super::{
    SabineVersion, ServiceError, ServiceResult, SystemRequirement, is_https_url, valid_app_id,
    valid_version,
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum UpdatePolicy {
    /// Sabine checks for releases and downloads them in the background; the
    /// app decides when to install.
    #[default]
    Automatic,
    /// The app checks and downloads when it asks to.
    Manual,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AppUpdateConfig {
    #[serde(flatten)]
    pub source: AppUpdateSource,
    #[serde(default = "stable_channel")]
    pub channel: String,
    #[serde(default)]
    pub policy: UpdatePolicy,
    #[serde(default)]
    pub install_mode: AppInstallMode,
    #[serde(default)]
    pub public_key: String,
    #[serde(default)]
    pub package_kind: Option<AppArtifactKind>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "provider", rename_all = "kebab-case")]
pub enum AppUpdateSource {
    Github { repository: String },
    Http { url: String },
    Schelf,
}

impl AppUpdateConfig {
    /// Whether Schelf vouches for the app, through its update feed or by
    /// having installed it, so the store's revocation list applies to it.
    pub fn follows_schelf(&self) -> bool {
        self.source == AppUpdateSource::Schelf || self.install_mode == AppInstallMode::Store
    }
}

impl AppUpdateSource {
    /// Checks the source, and that it serves `channel`.
    pub fn validate(&self, channel: &str) -> ServiceResult<()> {
        let problem = match self {
            Self::Github { .. } if channel != "stable" => {
                "GitHub update sources follow the repository's latest release, so their only channel is stable; use an http source for other channels"
            }
            Self::Github { repository } if !valid_github_repository(repository) => {
                "GitHub repository must be in owner/name form"
            }
            Self::Http { url } if !is_https_url(url) => "update manifests must use HTTPS",
            Self::Schelf if !valid_schelf_channel(channel) => {
                "Schelf channels contain only lowercase letters, digits and hyphens"
            }
            _ => return Ok(()),
        };
        Err(ServiceError::InvalidManifest(problem.to_string()))
    }

    pub fn manifest_url(&self, app_id: &str, channel: &str) -> ServiceResult<String> {
        self.validate(channel)?;
        Ok(match self {
            Self::Github { repository } => {
                format!(
                    "https://github.com/{repository}/releases/latest/download/sabine-update.json"
                )
            }
            Self::Http { url } => url.clone(),
            Self::Schelf => crate::schelf::feed_url(app_id, channel),
        })
    }
}

fn valid_schelf_channel(channel: &str) -> bool {
    !channel.is_empty()
        && channel
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum AppInstallMode {
    #[default]
    Managed,
    Package,
    Store,
}

pub(crate) fn stable_channel() -> String {
    "stable".to_string()
}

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
            update.source.manifest_url(&self.id, &update.channel)?;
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

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum AppArtifactKind {
    #[default]
    Archive,
    Deb,
    Rpm,
    Msi,
    Exe,
    Dmg,
    AppImage,
}

impl AppArtifactKind {
    pub fn requires_elevation(self) -> bool {
        matches!(self, Self::Deb | Self::Rpm | Self::Msi)
    }

    pub fn target_suffix(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Deb => "deb",
            Self::Rpm => "rpm",
            Self::Msi => "msi",
            Self::Exe => "exe",
            Self::Dmg => "dmg",
            Self::AppImage => "appimage",
        }
    }

    pub fn config_value(self) -> &'static str {
        match self {
            Self::AppImage => "app-image",
            _ => self.target_suffix(),
        }
    }
}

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

fn valid_github_repository(value: &str) -> bool {
    let Some((owner, name)) = value.split_once('/') else {
        return false;
    };
    !owner.is_empty()
        && !name.is_empty()
        && !name.contains('/')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'/'))
}
