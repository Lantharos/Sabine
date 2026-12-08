use sabine_runtime::DownloadProgress;

use super::{AppUpdateCheck, AppUpdateOffer, DownloadedUpdate, StandaloneUpdates};
use crate::SabineService;
use crate::types::{AppInstallMode, ServiceResult, UpdatePolicy, version_is_newer};

/// What a running app updates through: the computer's Sabine, or, for a
/// standalone app, its own cache folder.
pub enum AppUpdater {
    Shared {
        service: SabineService,
        id: String,
        running: String,
        policy: UpdatePolicy,
    },
    Standalone(StandaloneUpdates),
}

impl AppUpdater {
    /// The updater of `id`, registered with the computer's Sabine, when it
    /// has an update source and no store updates it.
    pub fn shared(id: &str, running: &str) -> Option<Self> {
        let service = SabineService::default();
        let update = service.app(id).ok()?.manifest.update?;
        (update.install_mode != AppInstallMode::Store).then(|| Self::Shared {
            service,
            id: id.to_string(),
            running: running.to_string(),
            policy: update.policy,
        })
    }

    /// Whether Sabine looks for and downloads releases on its own, rather
    /// than when the app asks.
    pub fn automatic(&self) -> bool {
        let policy = match self {
            Self::Shared { policy, .. } => *policy,
            Self::Standalone(updates) => updates.config().policy,
        };
        policy == UpdatePolicy::Automatic
    }

    /// A release newer than the running app, once it has soaked.
    pub fn check(&self) -> ServiceResult<Option<AppUpdateOffer>> {
        match self {
            Self::Shared {
                service,
                id,
                running,
                ..
            } => Ok(match service.check_app_update(id)? {
                AppUpdateCheck::Available(offer) if version_is_newer(&offer.version, running) => {
                    Some(offer)
                }
                _ => None,
            }),
            Self::Standalone(updates) => updates.check(),
        }
    }

    pub fn download(
        &self,
        offer: &AppUpdateOffer,
        progress: impl FnMut(DownloadProgress),
    ) -> ServiceResult<()> {
        match self {
            Self::Shared { service, id, .. } => {
                service.download_app_update(id, offer, progress).map(drop)
            }
            Self::Standalone(updates) => updates.download(offer, progress),
        }
    }

    /// The release that is downloaded and waits to be installed.
    pub fn downloaded(&self) -> ServiceResult<Option<DownloadedUpdate>> {
        match self {
            Self::Shared {
                service,
                id,
                running,
                ..
            } => service.downloaded_app_update(id, running),
            Self::Standalone(updates) => updates.downloaded(),
        }
    }
}
