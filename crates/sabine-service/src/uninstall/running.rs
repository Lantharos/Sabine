// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// Windows can't delete a program or library a process still runs, so an
// uninstaller ends the app first. The Restart Manager names every process
// holding the app's binaries; its start time tells a reused process id apart.

use std::{
    fs, io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use windows::{
    Win32::{
        Foundation::{
            ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, ERROR_SUCCESS, FILETIME, HANDLE,
            WAIT_OBJECT_0, WIN32_ERROR,
        },
        System::{
            RestartManager::{
                CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RM_UNIQUE_PROCESS, RmEndSession, RmGetList,
                RmRegisterResources, RmStartSession,
            },
            Threading::{
                GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
                PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
            },
        },
    },
    core::{Owned, PCWSTR, PWSTR},
};

use crate::{SabineService, ServiceResult};

const EXIT_WAIT_MS: u32 = 10_000;

impl SabineService {
    /// Ends every other process that runs a program or library from
    /// `install` or from the releases Sabine keeps for `id`.
    pub fn end_app_processes(&self, id: &str, install: &Path) -> ServiceResult<()> {
        let mut binaries = Vec::new();
        for directory in [install, &self.root.join("apps").join(id)] {
            collect_binaries(directory, &mut binaries)?;
        }
        let current = std::process::id();
        for process in processes_using(&binaries)? {
            if process.dwProcessId != current {
                end(&process)?;
            }
        }
        Ok(())
    }
}

fn collect_binaries(directory: &Path, binaries: &mut Vec<PathBuf>) -> io::Result<()> {
    let entries = match fs::read_dir(directory) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let path = entry.path();
        if file_type.is_dir() {
            collect_binaries(&path, binaries)?;
        } else if file_type.is_file()
            && path.extension().is_some_and(|extension| {
                extension.eq_ignore_ascii_case("exe") || extension.eq_ignore_ascii_case("dll")
            })
        {
            binaries.push(path);
        }
    }
    Ok(())
}

struct Session(u32);

impl Session {
    fn start() -> io::Result<Self> {
        let mut handle = 0;
        let mut key = [0_u16; CCH_RM_SESSION_KEY as usize + 1];
        check(unsafe { RmStartSession(&mut handle, None, PWSTR(key.as_mut_ptr())) })?;
        Ok(Self(handle))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = unsafe { RmEndSession(self.0) };
    }
}

fn processes_using(files: &[PathBuf]) -> io::Result<Vec<RM_UNIQUE_PROCESS>> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let session = Session::start()?;
    let names = files
        .iter()
        .map(|file| file.as_os_str().encode_wide().chain([0]).collect())
        .collect::<Vec<Vec<u16>>>();
    let pointers = names
        .iter()
        .map(|name| PCWSTR(name.as_ptr()))
        .collect::<Vec<_>>();
    check(unsafe { RmRegisterResources(session.0, Some(&pointers), None, None) })?;
    let mut processes = Vec::<RM_PROCESS_INFO>::new();
    loop {
        let mut needed = 0;
        let mut count = processes.len() as u32;
        let mut reasons = 0;
        let status = unsafe {
            RmGetList(
                session.0,
                &mut needed,
                &mut count,
                Some(processes.as_mut_ptr()),
                &mut reasons,
            )
        };
        if status == ERROR_MORE_DATA {
            processes.resize(needed as usize, RM_PROCESS_INFO::default());
            continue;
        }
        check(status)?;
        processes.truncate(count as usize);
        return Ok(processes.into_iter().map(|info| info.Process).collect());
    }
}

fn end(process: &RM_UNIQUE_PROCESS) -> io::Result<()> {
    let access = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
    let handle = match unsafe { OpenProcess(access, false, process.dwProcessId) } {
        Ok(handle) => unsafe { Owned::new(handle) },
        Err(error) if error.code() == ERROR_INVALID_PARAMETER.to_hresult() => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if started(*handle)? != process.ProcessStartTime {
        return Ok(());
    }
    let terminated = unsafe { TerminateProcess(*handle, 1) };
    if unsafe { WaitForSingleObject(*handle, EXIT_WAIT_MS) } != WAIT_OBJECT_0 {
        terminated?;
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("process {} didn't end", process.dwProcessId),
        ));
    }
    Ok(())
}

fn started(process: HANDLE) -> io::Result<FILETIME> {
    let [mut creation, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    unsafe { GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user) }?;
    Ok(creation)
}

fn check(status: WIN32_ERROR) -> io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status.0 as i32))
    }
}
