use serde::Deserialize;

/// One `[[menu]]` of the app menu bar, or an item of one.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct MenuEntry {
    pub id: String,
    pub label: String,
    pub role: Option<String>,
    pub accelerator: Option<String>,
    pub enabled: Option<bool>,
    pub checked: Option<bool>,
    pub separator: bool,
    pub items: Vec<MenuEntry>,
}
