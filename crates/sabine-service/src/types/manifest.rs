use std::collections::BTreeMap;

use serde::Deserialize;
use thermal_apps::SandboxSection;
use thermal_apps::manifest::{AppFile, AppSection, BindingsSection, InstallSection, MenuEntry};
use thermal_apps::updates::AppUpdatesSection;

use super::{PermissionsSection, SpellcheckSection};

/// `App.toml` as Sabine reads it: the sections every app has, and Sabine's.
#[derive(Debug, Default)]
pub struct SabineFile {
    pub app: AppSection,
    pub updates: Option<AppUpdatesSection>,
    pub sandbox: Option<SandboxSection>,
    pub install: InstallSection,
    pub bindings: Option<BindingsSection>,
    pub menu: Vec<MenuEntry>,
    pub sabine: SabineSection,
    pub web: WebSection,
    pub window: WindowSection,
    pub crash: CrashSection,
    pub permissions: PermissionsSection,
    pub spellcheck: SpellcheckSection,
    pub resources: BTreeMap<String, String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SabineSections {
    sabine: SabineSection,
    web: WebSection,
    window: WindowSection,
    crash: CrashSection,
    permissions: PermissionsSection,
    spellcheck: SpellcheckSection,
    resources: BTreeMap<String, String>,
}

impl SabineFile {
    /// Reads a manifest, and names every key in it that Sabine doesn't know,
    /// such as `web.dev_ulr`.
    pub fn parse(text: &str) -> Result<(Self, Vec<String>), toml::de::Error> {
        let (file, sections, unknown) = AppFile::parse::<SabineSections>(text)?;
        let AppFile {
            app,
            updates,
            sandbox,
            install,
            bindings,
            menu,
        } = file;
        let SabineSections {
            sabine,
            web,
            window,
            crash,
            permissions,
            spellcheck,
            resources,
        } = sections;
        Ok((
            Self {
                app,
                updates,
                sandbox,
                install,
                bindings,
                menu,
                sabine,
                web,
                window,
                crash,
                permissions,
                spellcheck,
                resources,
            },
            unknown,
        ))
    }
}

/// `[sabine]`: which Sabine runs the app.
#[derive(Debug, Default, Deserialize)]
pub struct SabineSection {
    /// The oldest Sabine build that runs the app, which bundles record.
    pub version: Option<String>,
    pub shared_runtime: Option<bool>,
    /// The app carries its own Chromium and Sabine host and never uses the
    /// Sabine installed on the computer.
    pub standalone: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct WebSection {
    pub root: Option<String>,
    pub dist: Option<String>,
    pub entry: Option<String>,
    pub build: Option<String>,
    pub url: Option<String>,
    pub dev_url: Option<String>,
    pub dev_port: Option<u16>,
    pub dev_command: Option<String>,
    #[serde(default)]
    pub allowed_origins: Vec<String>,
    #[serde(default)]
    pub local_files: bool,
}

#[derive(Debug, Default, Deserialize)]
pub struct WindowSection {
    #[serde(default)]
    pub splash: bool,
    pub splash_delay_ms: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
pub struct CrashSection {
    /// Where Chromium sends the app's crash reports. Without it, reports stay
    /// in the app's data folder.
    pub upload_url: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sabine_sections_beside_the_app() {
        let (file, unknown) = SabineFile::parse(
            "[app]\nid = \"com.example.tern\"\n[sabine]\nstandalone = true\n[web]\ndev_url = \"http://localhost:1\"",
        )
        .unwrap();
        assert_eq!(file.app.id.as_deref(), Some("com.example.tern"));
        assert_eq!(file.sabine.standalone, Some(true));
        assert_eq!(file.web.dev_url.as_deref(), Some("http://localhost:1"));
        assert!(unknown.is_empty());
    }
}
