use std::{fs, io, path::Path};

use super::desktop::{
    autostart::remove_app_autostart, native_messaging::remove_native_messaging_hosts,
};
use crate::{SabineService, ServiceError, ServiceResult};
use sabine_runtime::{FileLock, remove_path};

impl SabineService {
    /// Removes everything Sabine keeps for an app outside its installed files:
    /// the registration, login item, browser hosts launching from `install`,
    /// managed releases, staged updates and downloads. Browser profiles stay.
    pub fn forget_app(&self, id: &str, install: &Path) -> ServiceResult<()> {
        let lock = self.app_update_lock(id)?;
        self.forget_locked_app(id, install, &lock)?;
        drop(lock);
        self.remove_app_folder(id)
    }

    /// Forgets the app as [`Self::forget_app`] does, for a caller already
    /// holding its update `lock`.
    pub(crate) fn forget_locked_app(
        &self,
        id: &str,
        install: &Path,
        _lock: &FileLock,
    ) -> ServiceResult<()> {
        let directory = self.root.join("apps").join(id);
        let releases = directory.join("releases");
        remove_native_messaging_hosts(&[install, &releases])?;
        remove_app_autostart(id)?;
        for path in [
            releases,
            directory.join("pending-update.json"),
            self.root.join("downloads").join(id),
        ] {
            remove_path(&path)?;
        }
        match self.unregister(id) {
            Ok(_) | Err(ServiceError::AppNotFound(_)) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Removes the app's folder once only its update lock, which nothing
    /// holds any more, is left in it.
    pub(crate) fn remove_app_folder(&self, id: &str) -> ServiceResult<()> {
        let directory = self.root.join("apps").join(id);
        remove_path(&directory.join("update.lock"))?;
        match fs::remove_dir(&directory) {
            Err(error)
                if !matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
                ) =>
            {
                Err(error.into())
            }
            _ => Ok(()),
        }
    }
}
