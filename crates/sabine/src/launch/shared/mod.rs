mod unit;

use std::{
    ffi::{OsStr, OsString},
    io::{BufRead, BufReader, Write},
    os::unix::{fs::DirBuilderExt, net::UnixStream},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use unit::RuntimeUnit;

use crate::launch::browser::BrowserOptions;

const PROTOCOL: &str = "SABINE-RUNTIME 1";
const SOCKET_DIRECTORY: &str = "sabine-runtime";
const OPEN_DEADLINE: Duration = Duration::from_secs(10);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(20);
const RETRY_DELAY: Duration = Duration::from_millis(100);
const SOCKET_DELAY: Duration = Duration::from_millis(5);
const START_RETRY_DELAY: Duration = Duration::from_millis(250);
/// Where the runtime apps installed for every user share keeps the crash
/// reports of its browser, which no app's upload URL applies to.
const CRASH_FOLDER: &str = "crashes";

/// A window's browser in a shared runtime: the one Chromium that holds the
/// shared profiles, or this app alone when it isn't installed for every user,
/// and the window's own switches.
pub(crate) struct SharedLaunch {
    unit: RuntimeUnit,
    request: Vec<String>,
}

enum Attempt {
    Unreachable,
    Dropped,
    Refused(String),
}

impl SharedLaunch {
    /// Describes the request, or returns `None` when the window's switches
    /// cannot travel to the runtime.
    pub(crate) fn new(
        host: &Path,
        runtime_dir: &Path,
        binary_dir: &Path,
        options: &BrowserOptions,
        app_id: &str,
        window: &[OsString],
    ) -> Option<Self> {
        let mut request = vec![format!("--sabine-app-id={app_id}")];
        for switch in window {
            let switch = switch.to_str().filter(|switch| !switch.contains('\n'))?;
            request.push(switch.to_string());
        }
        let socket_directory =
            PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(SOCKET_DIRECTORY);
        let profiles = sabine_service::browser_profiles_root();
        let shared = installed_for_every_user(app_id);
        let user_data = if shared {
            sabine_service::shared_browser_profiles_root()
        } else {
            sabine_service::own_runtime_profiles_root(app_id)
        };
        let crashes = if shared {
            crate::launch::browser::crash_environment(user_data.join(CRASH_FOLDER), None)
        } else {
            crate::launch::browser::crash_environment(
                crate::diagnostics::CrashReports::for_app(app_id)
                    .folder()
                    .to_path_buf(),
                options.crash_upload_url.as_deref(),
            )
        };
        let mut global = Command::new(host);
        sabine_host::apply_runtime_resource_args(&mut global, runtime_dir);
        crate::launch::browser::apply_browser_launch_args(&mut global, options, false);
        global
            .arg("--sabine-runtime")
            .arg(format!("--root-cache-path={}", user_data.display()))
            .arg(format!("--sabine-profiles={}", profiles.display()))
            .arg(format!(
                "--sabine-data-dir={}",
                sabine_runtime::sabine_data_dir().display()
            ));
        let mut arguments = global
            .get_args()
            .map(OsStr::to_os_string)
            .collect::<Vec<_>>();
        let mut environment = vec![
            format!("LD_LIBRARY_PATH={}", binary_dir.display()),
            format!(
                "{}={}",
                crate::launch::browser::DISPLAY_DIR_ENV,
                socket_directory.display()
            ),
        ];
        if let Some(amd_debug) = crate::launch::browser::chromium_amd_debug(runtime_dir) {
            environment.push(format!("AMD_DEBUG={amd_debug}"));
        }
        if let Ok(display) = std::env::var("WAYLAND_DISPLAY") {
            environment.push(format!("WAYLAND_DISPLAY={display}"));
        }
        for (name, value) in crashes {
            environment.push(format!("{name}={}", value.to_str()?));
        }
        if shared {
            for (name, value) in crate::launch::sound::shared_runtime_environment() {
                environment.push(format!("{name}={value}"));
            }
        } else {
            for name in crate::launch::sound::VARIABLES {
                if let Ok(value) = std::env::var(name) {
                    environment.push(format!("{name}={value}"));
                }
            }
        }
        let expandable = |text: &OsStr| {
            text.as_encoded_bytes()
                .iter()
                .any(|byte| matches!(byte, b'$' | b'%'))
        };
        if arguments.iter().any(|argument| expandable(argument))
            || environment
                .iter()
                .any(|entry| expandable(OsStr::new(entry)))
            || expandable(host.as_os_str())
        {
            return None;
        }
        let key = instance_key(&user_data);
        if runtime_dir.starts_with(sabine_runtime::user_runtime_path()) {
            let leases = runtime_dir.join(".leases");
            std::fs::create_dir_all(&leases).ok()?;
            let lease = leases.join(format!("runtime-{key}.lease"));
            arguments.push(format!("--sabine-runtime-lease={}", lease.display()).into());
        }
        Some(Self {
            unit: RuntimeUnit {
                socket: socket_directory.join(format!("{key}.sock")),
                key,
                program: host.to_path_buf(),
                arguments,
                environment,
                directory: binary_dir.to_path_buf(),
            },
            request,
        })
    }

    /// Asks the shared runtime for the window's browser, starting the
    /// runtime when none is running. A runtime that is quitting drops the
    /// request, and systemd starts it again for the next one.
    pub(crate) fn open(&self) -> Result<(), String> {
        if let Some(directory) = self.unit.socket.parent() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(directory)
                .map_err(|error| error.to_string())?;
        }
        let deadline = Instant::now() + OPEN_DEADLINE;
        let mut last_start: Option<Instant> = None;
        loop {
            match self.ask() {
                Ok(()) => return Ok(()),
                Err(Attempt::Refused(reason)) => return Err(reason),
                Err(_) if Instant::now() >= deadline => {
                    return Err("the shared runtime did not answer".to_string());
                }
                Err(Attempt::Unreachable) => {
                    if last_start.is_none_or(|started| started.elapsed() >= START_RETRY_DELAY) {
                        sabine_platform::async_runtime().block_on(self.unit.start())?;
                        last_start = Some(Instant::now());
                    }
                    std::thread::sleep(SOCKET_DELAY);
                }
                Err(Attempt::Dropped) => std::thread::sleep(RETRY_DELAY),
            }
        }
    }

    fn ask(&self) -> Result<(), Attempt> {
        let mut stream =
            UnixStream::connect(&self.unit.socket).map_err(|_| Attempt::Unreachable)?;
        stream
            .set_read_timeout(Some(ANSWER_TIMEOUT))
            .map_err(|_| Attempt::Dropped)?;
        let mut request = format!("{PROTOCOL}\n");
        for switch in &self.request {
            request.push_str(switch);
            request.push('\n');
        }
        request.push('\n');
        stream
            .write_all(request.as_bytes())
            .map_err(|_| Attempt::Dropped)?;
        let mut answer = String::new();
        BufReader::new(stream)
            .read_line(&mut answer)
            .map_err(|_| Attempt::Dropped)?;
        let answer = answer.trim_end();
        if answer == "ok" {
            return Ok(());
        }
        match answer.split_once('\t') {
            Some(("error", reason)) => Err(Attempt::Refused(reason.to_string())),
            _ => Err(Attempt::Dropped),
        }
    }
}

/// Whether the app is installed for every user, by an administrator or the
/// system image. Only those apps share a runtime with each other; every other
/// app gets a runtime of its own, with its own user data folder.
fn installed_for_every_user(app_id: &str) -> bool {
    std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .is_ok_and(|executable| executable.starts_with(sabine_runtime::system_dir().join(app_id)))
}

/// Names the runtime after the user data folder it opens, since only one
/// Chromium can hold it: an update reaches the runtime once the one already
/// running has quit.
fn instance_key(user_data: &Path) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for part in [OsStr::new(PROTOCOL), user_data.as_os_str()] {
        for byte in part.as_encoded_bytes().iter().chain(&[0xff]) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("{hash:016x}")
}
