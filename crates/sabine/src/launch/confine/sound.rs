//! The sound server a confined app plays through when it doesn't record:
//! its own `pipewire-pulse` in front of the person's PipeWire, which refuses
//! every record stream, monitors included, whatever the app says about
//! itself. The person's own PulseAudio socket would let it record.

use std::{
    fs::File,
    io,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const SERVER: &str = "pipewire-pulse";
const ADDRESS: &str = "PULSE_SERVER";
const NO_SERVER: &str = "unix:/dev/null";
const STARTED: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(20);
/// Runs the server until either it exits or the app closes its end of the
/// pipe they share.
const SUPERVISOR: &str =
    "\"$1\" -c \"$2\" & pid=$!; (read -r _; kill \"$pid\" 2>/dev/null) & wait \"$pid\"";

/// Keeps the app's sound server running: it ends once the app closes its
/// end of the pipe they share.
pub(crate) struct PlaybackServer {
    running: Option<File>,
    child: Child,
    socket: PathBuf,
    config: PathBuf,
}

impl Drop for PlaybackServer {
    fn drop(&mut self) {
        self.running.take();
        let _ = self.child.try_wait();
        let _ = std::fs::remove_file(&self.socket);
        let _ = std::fs::remove_file(&self.config);
    }
}

fn config(socket: &Path) -> String {
    format!(
        r#"context.spa-libs = {{
    audio.convert.* = audioconvert/libspa-audioconvert
    support.* = support/libspa-support
}}
context.modules = [
    {{ name = libpipewire-module-protocol-native }}
    {{ name = libpipewire-module-client-node }}
    {{ name = libpipewire-module-adapter }}
    {{ name = libpipewire-module-metadata }}
    {{ name = libpipewire-module-protocol-pulse
        args = {{
            server.dbus-name = ""
            server.address = [ "unix:{}" ]
        }}
    }}
]
pulse.rules = [
    {{
        matches = [
            {{ pulse.server.type = "unix" }}
            {{ pulse.server.type = "!unix" }}
            {{ pulse.server.type = null }}
        ]
        actions = {{ quirks = [ block-record-stream ] }}
    }}
]
"#,
        socket.display()
    )
}

/// Starts the app's playback-only sound server in its own runtime folder and
/// points the app and everything it starts at it. Without `pipewire-pulse`
/// the app plays no sound.
pub(super) fn playback(folder: &Path) -> Option<PlaybackServer> {
    let (server, address) = match start(folder) {
        Ok((server, socket)) => (Some(server), format!("unix:{}", socket.display())),
        Err(error) => {
            sabine_runtime::report_error(
                "sandbox",
                format!("the app plays no sound, since it can't be kept from recording: {error}"),
            );
            (None, NO_SERVER.to_string())
        }
    };
    // SAFETY: the threads running before the app starts its windows read the
    // environment through the standard library, which serializes with this.
    unsafe { std::env::set_var(ADDRESS, address) };
    server
}

fn start(folder: &Path) -> io::Result<(PlaybackServer, PathBuf)> {
    let pid = std::process::id();
    let socket = folder.join(format!("pulse-native-{pid}"));
    let config_path = folder.join(format!("pulse-{pid}.conf"));
    let _ = std::fs::remove_file(&socket);
    std::fs::write(&config_path, config(&socket))?;
    let (input, running) = super::bus::pipe()?;
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(SUPERVISOR)
        .arg("sh")
        .arg(SERVER)
        .arg(&config_path)
        .stdin(Stdio::from(input))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    let running = File::from(running);
    let deadline = Instant::now() + STARTED;
    while !socket.exists() {
        if let Some(status) = child.try_wait()? {
            let _ = std::fs::remove_file(&config_path);
            return Err(io::Error::other(format!("{SERVER} exited with {status}")));
        }
        if Instant::now() > deadline {
            drop(running);
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&socket);
            let _ = std::fs::remove_file(&config_path);
            return Err(io::Error::other(format!("{SERVER} didn't start")));
        }
        thread::sleep(POLL);
    }
    Ok((
        PlaybackServer {
            running: Some(running),
            child,
            socket: socket.clone(),
            config: config_path,
        },
        socket,
    ))
}
