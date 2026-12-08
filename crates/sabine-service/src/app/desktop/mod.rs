pub(crate) mod autostart;
#[cfg(target_os = "linux")]
pub(crate) mod caches;
#[cfg(target_os = "linux")]
pub(crate) mod entries;
pub(crate) mod native_messaging;

#[cfg(unix)]
pub(crate) use sabine_runtime::home_dir;
#[cfg(target_os = "linux")]
pub(crate) use sabine_runtime::{config_home, data_home};

/// Quotes `value` as one argument of a desktop entry's `Exec` key.
#[cfg(target_os = "linux")]
pub(crate) fn desktop_exec(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('`', "\\`")
        .replace('$', "\\$")
        .replace('%', "%%");
    format!("\"{}\"", escaped.replace('\\', "\\\\"))
}
