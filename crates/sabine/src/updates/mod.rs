//! The app's own updates: Sabine finds, downloads and checks releases, and
//! the app decides what to show and when to install.

mod commands;
mod install;
mod state;

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use sabine_service::{AppUpdateOffer, AppUpdater, DownloadedUpdate, StandaloneUpdates};

pub use state::{AppUpdate, UpdateProgress, UpdateState, UpdateStatus};

pub(crate) use install::{APPLY_UPDATE_ARG, apply_standalone_update};

use crate::bridge::BridgeEventEmitter;
use crate::window::config::SabineWindowConfig;
use crate::{SabineError, SabineResult};

pub(crate) const STATE_EVENT: &str = "sabine.updates.state";
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

type Listener = Arc<dyn Fn(&UpdateState) + Send + Sync>;

/// The updates of the running app. Clones share one state.
#[derive(Clone)]
pub struct AppUpdates {
    inner: Arc<Inner>,
}

struct Inner {
    updater: Option<AppUpdater>,
    state: Mutex<UpdateState>,
    offer: Mutex<Option<AppUpdateOffer>>,
    busy: Mutex<()>,
    listeners: Mutex<Vec<Listener>>,
    emitter: BridgeEventEmitter,
}

impl AppUpdates {
    /// The updates of the app `config` describes. Development runs, apps
    /// without an update source and apps a store updates have none.
    pub(crate) fn start(config: &SabineWindowConfig, emitter: BridgeEventEmitter) -> Self {
        let updater = updater(config);
        let state = match &updater {
            None => UpdateState::new(UpdateStatus::Disabled),
            Some(updater) => match updater.downloaded() {
                Ok(Some(downloaded)) => UpdateState::downloaded(update_of(&downloaded)),
                _ => UpdateState::new(UpdateStatus::Idle),
            },
        };
        let automatic = updater.as_ref().is_some_and(AppUpdater::automatic);
        let updates = Self {
            inner: Arc::new(Inner {
                updater,
                state: Mutex::new(state),
                offer: Mutex::new(None),
                busy: Mutex::new(()),
                listeners: Mutex::new(Vec::new()),
                emitter,
            }),
        };
        if automatic {
            updates.keep_checking();
        }
        updates
    }

    pub fn state(&self) -> UpdateState {
        lock(&self.inner.state).clone()
    }

    /// Calls `listener` with every change to the state: a check starting,
    /// a release found, download progress, a finished download or a failure.
    pub fn on_change(&self, listener: impl Fn(&UpdateState) + Send + Sync + 'static) {
        lock(&self.inner.listeners).push(Arc::new(listener));
    }

    /// Looks for a release newer than the running app, and answers it. A
    /// release that is already downloaded counts.
    pub fn check(&self) -> SabineResult<Option<AppUpdate>> {
        let updater = self.updater()?;
        let _busy = lock(&self.inner.busy);
        if let Some(downloaded) = updater.downloaded().map_err(failed)? {
            let update = update_of(&downloaded);
            self.set(UpdateState::downloaded(update.clone()));
            return Ok(Some(update));
        }
        self.set(UpdateState::new(UpdateStatus::Checking));
        match updater.check() {
            Ok(Some(offer)) => {
                let update = offered(&offer);
                *lock(&self.inner.offer) = Some(offer);
                self.set(UpdateState::available(update.clone()));
                Ok(Some(update))
            }
            Ok(None) => {
                *lock(&self.inner.offer) = None;
                self.set(UpdateState::new(UpdateStatus::Idle));
                Ok(None)
            }
            Err(error) => {
                *lock(&self.inner.offer) = None;
                Err(self.fail(None, failed(error)))
            }
        }
    }

    /// Downloads the release the last check found, checking first when none
    /// did. Progress arrives through [`Self::on_change`].
    pub fn download(&self) -> SabineResult<AppUpdate> {
        if self.state().status != UpdateStatus::Available {
            self.check()?;
        }
        let updater = self.updater()?;
        let _busy = lock(&self.inner.busy);
        let state = self.state();
        if state.status == UpdateStatus::Downloaded {
            return Ok(state.update.expect("a downloaded state has its update"));
        }
        let offer = lock(&self.inner.offer)
            .clone()
            .ok_or_else(|| SabineError::Update("No newer release is available".into()))?;
        let update = offered(&offer);
        self.set(UpdateState::downloading(
            update.clone(),
            UpdateProgress::default(),
        ));
        let mut reported = Instant::now();
        let downloaded = updater.download(&offer, |progress| {
            if reported.elapsed() >= PROGRESS_INTERVAL {
                reported = Instant::now();
                self.set(UpdateState::downloading(
                    update.clone(),
                    UpdateProgress {
                        downloaded: progress.downloaded,
                        total: progress.total,
                    },
                ));
            }
        });
        match downloaded {
            Ok(()) => {
                self.set(UpdateState::downloaded(update.clone()));
                Ok(update)
            }
            Err(error) => Err(self.fail(Some(update), failed(error))),
        }
    }

    /// Starts installing the downloaded release. The app must quit right
    /// after, for the installer to replace it; the app then starts again.
    pub(crate) fn start_install(&self) -> SabineResult<()> {
        let updater = self.updater()?;
        if self.state().status != UpdateStatus::Downloaded {
            return Err(SabineError::Update("No update is downloaded yet".into()));
        }
        install::start_installer(updater).map_err(|error| {
            SabineError::Update(format!("Could not start installing the update: {error}"))
        })
    }

    fn keep_checking(&self) {
        let weak = Arc::downgrade(&self.inner);
        let spawned = std::thread::Builder::new()
            .name("sabine-updates".into())
            .spawn(move || {
                loop {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    let updates = AppUpdates { inner };
                    let found = updates.check();
                    if let Ok(Some(_)) = found
                        && updates.state().status == UpdateStatus::Available
                    {
                        let _ = updates.download();
                    }
                    drop(updates);
                    std::thread::sleep(CHECK_INTERVAL);
                }
            });
        if let Err(error) = spawned {
            sabine_runtime::report_error("updates", error);
        }
    }

    fn updater(&self) -> SabineResult<&AppUpdater> {
        self.inner
            .updater
            .as_ref()
            .ok_or_else(|| SabineError::Update("This app has no updates to look for".into()))
    }

    fn fail(&self, update: Option<AppUpdate>, error: SabineError) -> SabineError {
        sabine_runtime::report_error("updates", &error);
        self.set(UpdateState::failed(update, error.to_string()));
        error
    }

    fn set(&self, state: UpdateState) {
        *lock(&self.inner.state) = state.clone();
        self.inner.emitter.emit(
            STATE_EVENT,
            serde_json::to_value(&state).expect("the state is JSON"),
        );
        let listeners = lock(&self.inner.listeners).clone();
        for listener in listeners {
            listener(&state);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

fn updater(config: &SabineWindowConfig) -> Option<AppUpdater> {
    if config.dev_mode() {
        return None;
    }
    let id = config.app_id.as_deref()?;
    let version = config.app_version.as_deref()?;
    if config.standalone() {
        StandaloneUpdates::new(id, version, config.app_update.as_ref()?).map(AppUpdater::Standalone)
    } else {
        AppUpdater::shared(id, version)
    }
}

fn offered(offer: &AppUpdateOffer) -> AppUpdate {
    AppUpdate {
        version: offer.version.clone(),
        notes: offer.notes.clone(),
        published_at: offer.published_at.parse().ok(),
    }
}

fn update_of(downloaded: &DownloadedUpdate) -> AppUpdate {
    AppUpdate {
        version: downloaded.version.clone(),
        notes: downloaded.notes.clone(),
        published_at: downloaded.published_at.parse().ok(),
    }
}

fn failed(error: impl std::fmt::Display) -> SabineError {
    SabineError::Update(error.to_string())
}
