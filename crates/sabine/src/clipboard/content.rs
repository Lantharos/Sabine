use std::sync::Arc;

use serde::Deserialize;

pub(crate) const TEXT: &str = "text/plain";
const URI_LIST: &str = "text/uri-list";
const TEXT_ALIASES: [&str; 5] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    TEXT,
    "STRING",
    "TEXT",
];
const DEFAULT_TYPES: [&str; 3] = [TEXT, "text/html", URI_LIST];
/// The most one read takes from the clipboard, every type together: as much
/// as one bridge message carries to a page.
pub(crate) const MAX_READ_BYTES: usize = crate::bridge::frame::MAX_BODY_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Selection {
    Clipboard,
    Primary,
}

impl Selection {
    #[cfg(target_os = "linux")]
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Clipboard => 0,
            Self::Primary => 1,
        }
    }
}

/// Data on one of the desktop's selections, as MIME types and their bytes.
#[derive(Clone, Debug, Default)]
pub(crate) struct ClipboardContent {
    items: Vec<(String, Arc<[u8]>)>,
    #[cfg(target_os = "linux")]
    shared_files: Vec<std::path::PathBuf>,
}

impl ClipboardContent {
    pub(crate) fn push(&mut self, mime: impl Into<String>, bytes: impl Into<Arc<[u8]>>) {
        self.items.push((mime.into(), bytes.into()));
    }

    pub(crate) fn items(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.items
            .iter()
            .map(|(mime, bytes)| (mime.as_str(), bytes.as_ref()))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Lets receivers in a sandbox open the files in `text/uri-list` through
    /// the document portal. Only the app's own pages share files: a list any
    /// other page writes stays a list of names.
    #[cfg(target_os = "linux")]
    pub(crate) fn share_files(&mut self) {
        self.shared_files = self
            .bytes_for(URI_LIST)
            .map(|list| super::transfer::files_in(&list))
            .unwrap_or_default();
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn shared_files(&self) -> &[std::path::PathBuf] {
        &self.shared_files
    }

    /// The types to advertise: every item, plus the older names of plain text,
    /// and first the file transfer when the content shares files, which
    /// receivers in a sandbox look for.
    #[cfg(target_os = "linux")]
    pub(crate) fn offered_types(&self) -> Vec<String> {
        let transfer: &[&str] = if self.shared_files.is_empty() {
            &[]
        } else {
            &super::transfer::TYPES
        };
        let mut types = transfer
            .iter()
            .map(|mime| mime.to_string())
            .chain(self.items.iter().map(|(mime, _)| mime.clone()))
            .collect::<Vec<_>>();
        if self.items.iter().any(|(mime, _)| mime == TEXT) {
            types.extend(
                TEXT_ALIASES
                    .iter()
                    .filter(|alias| **alias != TEXT)
                    .map(|alias| alias.to_string()),
            );
        }
        types
    }
    #[cfg(target_os = "linux")]
    pub(crate) fn bytes_for(&self, mime: &str) -> Option<Arc<[u8]>> {
        let wanted = if TEXT_ALIASES.contains(&mime) {
            TEXT
        } else {
            mime
        };
        self.items
            .iter()
            .find(|(item, _)| item == wanted)
            .map(|(_, bytes)| Arc::clone(bytes))
    }
}

/// Non-empty, non-comment URI lines from a `text/uri-list` payload.
pub(crate) fn uri_list_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

/// The local file paths carried in a `text/uri-list` payload.
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) fn uri_list_files(uri_list: &[u8]) -> Vec<std::path::PathBuf> {
    let text = String::from_utf8_lossy(uri_list);
    uri_list_lines(&text)
        .filter_map(|line| url::Url::parse(line).ok()?.to_file_path().ok())
        .collect()
}

/// Chooses which offered types to read and the type each is reported as:
/// plain text under any of its names, and by default HTML, file lists and
/// one image.
pub(crate) fn read_plan(offered: &[String], requested: Option<&[String]>) -> Vec<(String, String)> {
    let default_types = DEFAULT_TYPES.map(String::from);
    let wanted = requested.unwrap_or(&default_types);
    let mut plan = Vec::new();
    for mime in wanted {
        let source = if mime == TEXT {
            TEXT_ALIASES
                .iter()
                .find(|alias| offered.iter().any(|offer| offer == *alias))
                .map(|alias| alias.to_string())
        } else {
            offered.iter().find(|offer| *offer == mime).cloned()
        };
        if let Some(source) = source {
            plan.push((source, mime.clone()));
        }
    }
    if requested.is_none()
        && let Some(image) = offered
            .iter()
            .find(|offer| *offer == "image/png")
            .or_else(|| offered.iter().find(|offer| offer.starts_with("image/")))
    {
        plan.push((image.clone(), image.clone()));
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(types: &[&str]) -> Vec<String> {
        types.iter().map(|mime| mime.to_string()).collect()
    }

    #[test]
    fn plain_text_is_read_from_its_best_offered_name() {
        let plan = read_plan(&offered(&["STRING", "UTF8_STRING", "image/jpeg"]), None);
        assert_eq!(
            plan,
            [
                ("UTF8_STRING".into(), TEXT.into()),
                ("image/jpeg".into(), "image/jpeg".into())
            ]
        );
    }

    #[test]
    fn requested_types_limit_the_read() {
        let plan = read_plan(
            &offered(&["text/plain;charset=utf-8", "text/html", "image/png"]),
            Some(&[TEXT.to_string()]),
        );
        assert_eq!(plan, [("text/plain;charset=utf-8".into(), TEXT.into())]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn text_is_served_under_every_name() {
        let mut content = ClipboardContent::default();
        content.push(TEXT, b"hello".as_slice());
        assert!(content.offered_types().contains(&"UTF8_STRING".to_string()));
        assert_eq!(
            content.bytes_for("STRING").as_deref(),
            Some(b"hello".as_slice())
        );
    }
}
