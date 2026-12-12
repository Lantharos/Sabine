mod section;

use serde::{Deserialize, Serialize};

pub use section::AppUpdatesSection;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum UpdatePolicy {
    /// The app's update service checks for releases and downloads them in the background; the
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
    pub fn validate(&self, channel: &str) -> Result<(), String> {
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
        Err(problem.to_string())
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

/// The channel an app follows unless it names another.
pub fn stable_channel() -> String {
    "stable".to_string()
}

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

fn is_https_url(value: &str) -> bool {
    value.starts_with("https://") && value.len() > "https://".len()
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
