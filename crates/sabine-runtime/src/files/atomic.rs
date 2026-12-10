use std::{
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A unique sibling path next to `path`, scoped by PID and an atomic counter
/// so concurrent writers never collide on the same staging file.
pub fn unique_temp_path(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(OsString::from)
        .unwrap_or_else(|| OsString::from("sabine"));
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    name.push(format!(".{}.{seq}.{suffix}", std::process::id()));
    match path.parent() {
        Some(parent) => parent.join(name),
        None => PathBuf::from(name),
    }
}

/// Replaces `path` with `contents` so readers see either the old file or the
/// complete new one, even across a crash.
pub fn write_file_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = unique_temp_path(path, "new");
    let write_result = (|| -> io::Result<()> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        replace_file(&temporary, path)
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    write_result
}

pub fn write_json_atomic(path: &Path, value: &impl serde::Serialize) -> io::Result<()> {
    write_file_atomic(path, &serde_json::to_vec_pretty(value)?)
}

/// Moves a completed `temporary` file over `destination` and makes the rename durable.
pub fn replace_file(temporary: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(temporary, destination)?;
    match destination.parent() {
        Some(parent) => sync_directory(parent),
        None => Ok(()),
    }
}

/// Flushes a directory's entries, so renames inside it survive a crash.
pub fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    fs::File::open(path)?.sync_all()?;
    #[cfg(windows)]
    let _ = path;
    Ok(())
}
