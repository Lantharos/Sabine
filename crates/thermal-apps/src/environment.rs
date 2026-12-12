use std::path::{Path, PathBuf};

/// Selects development isolation independently of Rust's optimization profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppEnvironment {
    Development,
    Production,
}

impl AppEnvironment {
    /// The variable that selects the environment, at run time and while the
    /// app compiles.
    pub const VARIABLE: &str = "THERMAL_ENV";

    /// The environment this run uses. Builds made for production always run
    /// in production; other builds follow `THERMAL_ENV` at run time and run
    /// in production without it.
    pub fn current() -> Self {
        if Self::production_build() {
            return Self::Production;
        }
        match std::env::var(Self::VARIABLE).as_deref() {
            Ok("development") => Self::Development,
            _ => Self::Production,
        }
    }

    /// Whether this binary was built for production, with `THERMAL_ENV` set
    /// to `production` while it compiled. Production builds ignore the
    /// variables that point a development run at its project.
    pub fn production_build() -> bool {
        cfg!(thermal_production_build)
    }

    /// The environment an app id was registered from.
    pub fn of(app_id: &str) -> Self {
        if app_id.ends_with(".dev") {
            Self::Development
        } else {
            Self::Production
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Production => "production",
        }
    }

    /// Development apps have distinct registration, browser storage and desktop identities.
    pub fn app_id(self, id: &str) -> String {
        match self {
            Self::Development if Self::of(id) == Self::Production => format!("{id}.dev"),
            _ => id.to_owned(),
        }
    }

    /// The folder an app keeps its files in: its app id below the desktop's
    /// data folder (`%APPDATA%`, `~/Library/Application Support` or
    /// `$XDG_DATA_HOME`), which the app's sandbox lets it write. Development
    /// runs use the `.dev` app id.
    pub fn app_data_dir(self, app_id: &str) -> PathBuf {
        dirs::data_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join(self.app_id(app_id))
    }

    /// The folder an app keeps its logs in: `$XDG_STATE_HOME/<app id>/logs`
    /// on Linux, `~/Library/Logs/<app id>` on macOS and
    /// `%LOCALAPPDATA%\<app id>\logs` on Windows.
    pub fn app_log_dir(self, app_id: &str) -> PathBuf {
        let app_id = self.app_id(app_id);
        #[cfg(target_os = "macos")]
        let folder = dirs::home_dir().map(|home| home.join("Library/Logs").join(app_id));
        #[cfg(target_os = "linux")]
        let folder = dirs::state_dir().map(|state| state.join(app_id).join("logs"));
        #[cfg(target_os = "windows")]
        let folder = dirs::data_local_dir().map(|local| local.join(app_id).join("logs"));
        folder.unwrap_or_else(|| std::env::temp_dir().join("app-logs"))
    }

    /// Keeps an existing production data location and isolates development below it.
    /// This computes the path without creating directories or moving existing data.
    pub fn data_dir(self, production: impl AsRef<Path>) -> PathBuf {
        match self {
            Self::Development => production.as_ref().join("development"),
            Self::Production => production.as_ref().to_path_buf(),
        }
    }
}
