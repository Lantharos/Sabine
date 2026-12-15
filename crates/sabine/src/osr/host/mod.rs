mod accessibility;
mod config;
mod events;
mod input;
mod lifecycle;
mod multi;
mod native;
mod page;
mod paint;
mod print;
mod socket;
#[cfg(target_os = "linux")]
mod surfaces;
pub(in crate::osr) mod types;
mod ui;
pub(in crate::osr) mod viewport;

use std::sync::LazyLock;
use std::time::Instant;

use sabine_platform::shell::EventLoop;

pub(crate) use config::OsrHostConfig;

use multi::{MultiWindowHost, read_initial_open};

static STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);

pub(crate) fn run() -> Result<(), String> {
    LazyLock::force(&STARTED);
    #[cfg(target_os = "linux")]
    let surface_claims = crate::surface::take_host_end();
    crate::render::load_fonts();
    let (first_id, config) = read_initial_open(&mut std::io::stdin().lock())?;
    let mut event_loop = EventLoop::new(cfg!(target_os = "macos") && config.skip_taskbar)?;
    let proxy = event_loop.create_proxy();
    let mut host = MultiWindowHost::new(first_id, config, proxy);
    #[cfg(target_os = "linux")]
    if let Some(claims) = surface_claims {
        host.serve_surface_claims(claims);
    }
    let ran = event_loop.run(&mut host);
    let failure = host.failure.take();
    drop(host);
    ran?;
    failure.map_or(Ok(()), Err)
}

pub(super) fn trace_host(config: &OsrHostConfig, stage: impl AsRef<str>) {
    if !crate::launch::metrics::trace_enabled() {
        return;
    }
    let label = config.app_id.as_deref().unwrap_or(&*config.title);
    eprintln!(
        "sabine trace [{label}] osr-host pid={} +{}ms {}",
        std::process::id(),
        STARTED.elapsed().as_millis(),
        stage.as_ref()
    );
}
