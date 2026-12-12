use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
pub struct AppSection {
    pub id: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub maintainer: Option<String>,
    pub license: Option<String>,
    pub homepage: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub installer_image: Option<String>,
    #[serde(default)]
    pub mime_types: Vec<String>,
    #[serde(default)]
    pub extensions: BTreeMap<String, Vec<String>>,
    pub generic_name: Option<String>,
    pub categories: Option<Vec<String>>,
    #[serde(default)]
    pub keywords: Vec<String>,
    pub listed: Option<bool>,
    pub autostart_arguments: Option<String>,
    #[serde(default)]
    pub actions: Vec<AppAction>,
    pub cargo_manifest: Option<String>,
    pub command: Option<String>,
}

/// Something people start the app for from its launcher, Dock or taskbar
/// menu, such as opening a new window. The app starts with its arguments, or
/// a running app gets them as a second launch would.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AppAction {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub arguments: Vec<String>,
}

impl AppAction {
    /// Checks every action, and that no two share an id.
    pub fn validate_all(actions: &[Self]) -> Result<(), String> {
        for (index, action) in actions.iter().enumerate() {
            action.validate()?;
            if actions[..index].iter().any(|other| other.id == action.id) {
                return Err(format!("two app actions share the id {}", action.id));
            }
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), String> {
        if self.id.is_empty()
            || !self
                .id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err(format!(
                "app action id {:?} may contain only letters, digits and hyphens",
                self.id
            ));
        }
        if self.name.trim().is_empty()
            || std::iter::once(&self.name)
                .chain(&self.arguments)
                .any(|text| text.chars().any(char::is_control))
        {
            return Err(format!(
                "app action {} needs a name, and its name and arguments may contain no control characters",
                self.id
            ));
        }
        Ok(())
    }
}

impl AppSection {
    /// The Cargo manifest of the app's executable.
    pub fn cargo_manifest(&self, source_dir: &Path) -> PathBuf {
        source_dir.join(self.cargo_manifest.as_deref().unwrap_or("Cargo.toml"))
    }
}
