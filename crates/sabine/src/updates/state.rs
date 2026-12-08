use serde::Serialize;

/// A release of the app newer than the one running.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdate {
    pub version: String,
    /// What changed, as the release's publisher wrote it.
    pub notes: Option<String>,
    /// When the release was published, in seconds since 1970.
    pub published_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateStatus {
    /// The app has no updates: it runs in development, has no update source,
    /// or a store updates it.
    Disabled,
    Idle,
    Checking,
    Available,
    Downloading,
    /// Downloaded and checked, ready to install.
    Downloaded,
    Error,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct UpdateProgress {
    pub downloaded: u64,
    /// The size of the download, when the server tells it.
    pub total: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpdateState {
    pub status: UpdateStatus,
    pub update: Option<AppUpdate>,
    pub progress: Option<UpdateProgress>,
    pub error: Option<String>,
}

impl UpdateState {
    pub(super) fn new(status: UpdateStatus) -> Self {
        Self {
            status,
            update: None,
            progress: None,
            error: None,
        }
    }

    pub(super) fn available(update: AppUpdate) -> Self {
        Self {
            update: Some(update),
            ..Self::new(UpdateStatus::Available)
        }
    }

    pub(super) fn downloading(update: AppUpdate, progress: UpdateProgress) -> Self {
        Self {
            update: Some(update),
            progress: Some(progress),
            ..Self::new(UpdateStatus::Downloading)
        }
    }

    pub(super) fn downloaded(update: AppUpdate) -> Self {
        Self {
            update: Some(update),
            ..Self::new(UpdateStatus::Downloaded)
        }
    }

    pub(super) fn failed(update: Option<AppUpdate>, error: String) -> Self {
        Self {
            update,
            error: Some(error),
            ..Self::new(UpdateStatus::Error)
        }
    }
}
