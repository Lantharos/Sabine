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

use winit::event_loop::EventLoop;
#[cfg(target_os = "macos")]
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
#[cfg(target_os = "linux")]
use winit::platform::wayland::EventLoopBuilderExtWayland;

pub(crate) use config::OsrHostConfig;

use multi::{MultiWindowHost, read_initial_open};

static STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);

pub(crate) fn run() -> Result<(), String> {
    LazyLock::force(&STARTED);
    #[cfg(target_os = "linux")]
    let surface_claims = crate::surface::take_host_end();
    crate::render::load_fonts();
    let (first_id, config) = read_initial_open(&mut std::io::stdin().lock())?;
    let mut event_loop_builder = EventLoop::builder();
    #[cfg(target_os = "linux")]
    event_loop_builder.with_reconnect(true);
    #[cfg(target_os = "macos")]
    if config.skip_taskbar {
        event_loop_builder.with_activation_policy(ActivationPolicy::Accessory);
    }
    let mut event_loop = event_loop_builder
        .build()
        .map_err(|error| error.to_string())?;
    let proxy = event_loop.create_proxy();
    let mut host = MultiWindowHost::new(first_id, config, proxy);
    #[cfg(target_os = "linux")]
    if let Some(claims) = surface_claims {
        host.serve_surface_claims(claims);
    }
    let ran = event_loop
        .run_on_demand_ext()
        .ok_or_else(|| "The event loop can't run on demand here".to_string())
        .and_then(|on_demand| {
            on_demand
                .run_app_on_demand(&mut host)
                .map_err(|error| error.to_string())
        });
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
