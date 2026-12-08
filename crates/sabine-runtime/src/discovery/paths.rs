use std::{
    io,
    path::{Component, Path, PathBuf},
};

/// The machine-wide Sabine directory. An administrator or OS image fills it
/// with `sabine runtime install --system-wide`; every user reads it and
/// nothing writes to it while apps run.
pub fn system_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        program_files().join("Sabine")
    }
    #[cfg(target_os = "macos")]
    {
        PathBuf::from("/Library/Application Support/Sabine")
    }
    #[cfg(target_os = "linux")]
    {
        PathBuf::from("/usr/lib/sabine")
    }
}

#[cfg(target_os = "windows")]
pub fn program_files() -> PathBuf {
    std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"))
}

pub fn system_runtime_path() -> PathBuf {
    system_dir().join("runtimes").join("cef")
}

/// Where `path` lands when a system-wide installation is staged into `root`,
/// such as an OS image or a package build directory.
pub fn path_in_root(root: Option<&Path>, path: &Path) -> PathBuf {
    let Some(root) = root else {
        return path.to_path_buf();
    };
    root.join(
        path.components()
            .filter(|component| matches!(component, Component::Normal(_)))
            .collect::<PathBuf>(),
    )
}

/// The per-user directory that holds every piece of shared Sabine state:
/// the service binaries, runtimes, app registry, downloads, and logs.
pub fn sabine_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    let (base, name) = (
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(dirs::data_local_dir),
        "Sabine",
    );
    #[cfg(target_os = "macos")]
    let (base, name) = (dirs::data_dir(), "Sabine");
    #[cfg(target_os = "linux")]
    let (base, name) = (dirs::data_dir(), "sabine");
    base.expect("Sabine keeps its data in the home directory, which is unknown")
        .join(name)
}

pub fn home_dir() -> io::Result<PathBuf> {
    known(dirs::home_dir())
}

/// Where the user's applications, icons and other data go.
#[cfg(target_os = "linux")]
pub fn data_home() -> io::Result<PathBuf> {
    known(dirs::data_dir())
}

/// Where the user's settings, autostart entries and services go.
#[cfg(target_os = "linux")]
pub fn config_home() -> io::Result<PathBuf> {
    known(dirs::config_dir())
}

fn known(directory: Option<PathBuf>) -> io::Result<PathBuf> {
    directory
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the home directory is unknown"))
}

pub fn user_runtime_path() -> PathBuf {
    sabine_data_dir().join("runtimes").join("cef")
}

pub fn bundled_runtime_path(app_dir: &Path) -> PathBuf {
    app_dir.join("runtimes").join("cef")
}

pub fn runtime_version_path(version: &str) -> PathBuf {
    user_runtime_path().join(format!("{version}-minimal"))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn runtime_execution_path(runtime: &Path) -> std::io::Result<PathBuf> {
    let fingerprint = crate::Fingerprint::default()
        .path(&runtime.canonicalize()?)
        .finish();
    Ok(sabine_data_dir().join("executions").join(fingerprint))
}
