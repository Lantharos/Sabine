mod app;
mod menu;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::SandboxSection;
use crate::updates::AppUpdatesSection;

pub use app::{AppAction, AppSection};
pub use menu::MenuEntry;

/// The file an app describes itself in, beside its executable or at the top
/// of its project.
pub const FILE_NAME: &str = "App.toml";

/// The sections of `App.toml` every app has, whatever framework draws it.
/// Frameworks read their own sections from the same file.
#[derive(Debug, Default, Deserialize)]
pub struct AppFile {
    #[serde(default)]
    pub app: AppSection,
    pub updates: Option<AppUpdatesSection>,
    pub sandbox: Option<SandboxSection>,
    #[serde(default)]
    pub install: InstallSection,
    pub bindings: Option<BindingsSection>,
    #[serde(default)]
    pub menu: Vec<MenuEntry>,
}

impl AppFile {
    /// Reads `App.toml` with the sections `F` of the framework the app is
    /// built on, and names every key neither knows, such as `app.nmae`.
    pub fn parse<F: DeserializeOwned>(
        text: &str,
    ) -> Result<(Self, F, Vec<String>), toml::de::Error> {
        let (file, unknown_here) = parse_noting_unknown::<Self>(text)?;
        let (framework, unknown_there) = parse_noting_unknown::<F>(text)?;
        Ok((
            file,
            framework,
            unknown_to_both(&unknown_here, &unknown_there),
        ))
    }
}

#[derive(Debug, Deserialize)]
pub struct BindingsSection {
    pub path: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct InstallSection {
    pub command: Option<String>,
}

fn parse_noting_unknown<T: DeserializeOwned>(
    text: &str,
) -> Result<(T, Vec<String>), toml::de::Error> {
    let mut unknown = Vec::new();
    let parsed = serde_ignored::deserialize(toml::Deserializer::parse(text)?, |key| {
        unknown.push(key.to_string())
    })?;
    Ok((parsed, unknown))
}

fn unknown_to_both(here: &[String], there: &[String]) -> Vec<String> {
    let covered = |reports: &[String], key: &String| {
        reports
            .iter()
            .any(|report| key == report || key.starts_with(&format!("{report}.")))
    };
    let mut unknown: Vec<String> = here
        .iter()
        .filter(|key| covered(there, key))
        .chain(there.iter().filter(|key| covered(here, key)))
        .cloned()
        .collect();
    unknown.sort();
    unknown.dedup();
    unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default, Deserialize)]
    struct Framework {
        #[serde(default)]
        web: Web,
    }

    #[derive(Debug, Default, Deserialize)]
    struct Web {
        dev_url: Option<String>,
    }

    #[test]
    fn reads_both_sides_and_names_keys_neither_knows() {
        let (file, framework, unknown) = AppFile::parse::<Framework>(
            "[app]\nname = \"Tern\"\nnmae = \"Tern\"\n[web]\ndev_url = \"http://localhost:1\"\ndev_ulr = \"http://localhost:1\"\n[sound]\nvolume = 1",
        )
        .unwrap();
        assert_eq!(file.app.name.as_deref(), Some("Tern"));
        assert_eq!(framework.web.dev_url.as_deref(), Some("http://localhost:1"));
        assert_eq!(unknown, ["app.nmae", "sound", "web.dev_ulr"]);
    }

    #[test]
    fn reads_app_actions() {
        let (file, _, _) = AppFile::parse::<toml::Table>(
            "[[app.actions]]\nid = \"new-window\"\nname = \"New Window\"\narguments = [\"--new-window\"]",
        )
        .unwrap();
        let action = &file.app.actions[0];
        assert_eq!(action.arguments, ["--new-window"]);
        assert!(AppAction::validate_all(&file.app.actions).is_ok());
        let invalid = AppAction {
            id: "new window".into(),
            ..action.clone()
        };
        assert!(AppAction::validate_all(&[invalid]).is_err());
        assert!(AppAction::validate_all(&[action.clone(), action.clone()]).is_err());
    }
}
