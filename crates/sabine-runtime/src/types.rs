use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuntimeMode {
    SystemRequired,
    SystemPreferred,
    SharedPreferred,
    Bundled,
}

#[derive(Clone, Debug)]
pub struct RuntimeInfo {
    pub version: String,
    pub location: RuntimeLocation,
    pub verified: bool,
}

/// What removing a user-local runtime version did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeRemoval {
    Removed,
    /// These processes still run on it, so it was kept.
    InUse(Vec<u32>),
    NotFound,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeLocation {
    System(PathBuf),
    UserLocal(PathBuf),
    Bundled(PathBuf),
}

impl RuntimeLocation {
    pub fn path(&self) -> &std::path::Path {
        match self {
            Self::System(p) | Self::UserLocal(p) | Self::Bundled(p) => p,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RuntimeConfig {
    pub mode: RuntimeMode,
    pub allow_user_install: bool,
    pub allow_bundled: bool,
    pub bundled_dir: Option<PathBuf>,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            mode: RuntimeMode::SharedPreferred,
            allow_user_install: true,
            allow_bundled: true,
            bundled_dir: None,
        }
    }
}

/// The runtime an update leaves in place, and whether it was downloaded just now.
#[derive(Clone, Debug)]
pub struct RuntimeUpdate {
    pub runtime: RuntimeInfo,
    pub installed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeInstallStep {
    Preparing,
    Downloading,
    Verifying,
    Extracting,
    Installing,
    Complete,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeInstallProgress {
    pub step: RuntimeInstallStep,
    pub fraction: Option<f32>,
    pub message: String,
}

impl RuntimeInstallProgress {
    pub fn new(
        step: RuntimeInstallStep,
        fraction: Option<f32>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            step,
            fraction: fraction.map(|value| value.clamp(0.0, 1.0)),
            message: message.into(),
        }
    }
}
