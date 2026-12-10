use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

/// Copies the contents of `source` into `destination`, following links while
/// rejecting symbolic link cycles.
pub fn copy_directory(source: &Path, destination: &Path) -> io::Result<()> {
    let mut ancestors = HashSet::new();
    copy_directory_inner(source, destination, &mut ancestors)
}

fn copy_directory_inner(
    source: &Path,
    destination: &Path,
    ancestors: &mut HashSet<PathBuf>,
) -> io::Result<()> {
    let canonical = fs::canonicalize(source)?;
    if !ancestors.insert(canonical.clone()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("symbolic link loop while copying {}", source.display()),
        ));
    }
    let result = (|| -> io::Result<()> {
        fs::create_dir_all(destination)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let source_path = entry.path();
            let destination_path = destination.join(entry.file_name());
            if source_path.is_dir() {
                copy_directory_inner(&source_path, &destination_path, ancestors)?;
            } else {
                fs::copy(&source_path, &destination_path)?;
            }
        }
        Ok(())
    })();
    ancestors.remove(&canonical);
    result
}

pub fn make_executable(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))
    }
    #[cfg(windows)]
    {
        let _ = path;
        Ok(())
    }
}

/// Removes a file, treating one that is already gone as removed.
pub fn remove_file_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Removes a file, link or directory tree, treating one that is already gone
/// as removed. A link to a directory is removed, not what it points to.
pub fn remove_path(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.is_symlink() => fs::remove_dir_all(path),
        #[cfg(windows)]
        Ok(metadata) if metadata.is_dir() => fs::remove_dir(path),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Writes `contents` to `path` unless it already holds them, and answers
/// whether it wrote.
pub fn write_if_changed(path: &Path, contents: &[u8]) -> io::Result<bool> {
    if fs::read(path).is_ok_and(|current| current == contents) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, contents)?;
    Ok(true)
}

/// Removes a directory tree, treating one that is already gone as removed.
pub fn remove_directory_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
