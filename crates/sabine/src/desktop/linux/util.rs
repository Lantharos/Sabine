use std::{env, io, path::PathBuf};

pub(super) use sabine_runtime::{config_home, data_home};

pub(super) fn desktop_value(value: &str) -> String {
    value.replace(['\n', '\r'], " ")
}

/// The directories desktops search for application entries, most specific
/// first.
pub(super) fn application_dirs() -> io::Result<Vec<PathBuf>> {
    let system = env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
    Ok(std::iter::once(data_home()?)
        .chain(
            system
                .split(':')
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from),
        )
        .map(|dir| dir.join("applications"))
        .collect())
}
