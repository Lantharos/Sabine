use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread;
use std::time::Duration;

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_callback::WlCallback;
use wayland_client::protocol::wl_output::{self, WlOutput};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_manager_v1::ZxdgOutputManagerV1;
use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_v1::{self, ZxdgOutputV1};
use winit::monitor::MonitorHandle;

use super::DisplayRect;

/// The compositor describes a change to its outputs in a burst of events,
/// which wakes the window once after this long.
const SETTLE: Duration = Duration::from_millis(100);
const OUTPUT_VERSION: u32 = 4;

/// Wakes the window whenever the compositor adds, removes or changes an
/// output, over a connection of its own that ends when dropped.
pub struct DisplayWatcher {
    stopped: Arc<AtomicBool>,
    wake_stop: Option<(Connection, QueueHandle<Outputs>)>,
    thread: Option<thread::JoinHandle<()>>,
}

impl DisplayWatcher {
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let stopped = Arc::new(AtomicBool::new(false));
        let Ok(connection) = Connection::connect_to_env() else {
            return Self {
                stopped,
                wake_stop: None,
                thread: None,
            };
        };
        let Ok((globals, queue)) = registry_queue_init::<Outputs>(&connection) else {
            return Self {
                stopped,
                wake_stop: None,
                thread: None,
            };
        };
        let wake_stop = Some((connection.clone(), queue.handle()));
        let thread_stopped = Arc::clone(&stopped);
        let thread = thread::Builder::new()
            .name("sabine-displays".into())
            .spawn(move || {
                let _ = watch(globals, queue, &thread_stopped, &wake);
            })
            .ok();
        Self {
            stopped,
            wake_stop,
            thread,
        }
    }
}

impl Drop for DisplayWatcher {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Some((connection, handle)) = self.wake_stop.take() {
            let _ = connection.display().sync(&handle, ());
            let _ = connection.flush();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn watch(
    globals: wayland_client::globals::GlobalList,
    mut queue: wayland_client::EventQueue<Outputs>,
    stopped: &AtomicBool,
    wake: &impl Fn(),
) -> Result<(), String> {
    let handle = queue.handle();
    let mut outputs = Outputs {
        manager: globals.bind(&handle, 1..=3, ()).ok(),
        bound: HashMap::new(),
        changed: false,
    };
    for global in globals.contents().clone_list() {
        if global.interface == WlOutput::interface().name {
            outputs.watch(globals.registry(), global.name, global.version, &handle);
        }
    }
    queue
        .roundtrip(&mut outputs)
        .map_err(|error| error.to_string())?;
    outputs.changed = false;
    while !stopped.load(Ordering::Acquire) {
        queue
            .blocking_dispatch(&mut outputs)
            .map_err(|error| error.to_string())?;
        if stopped.load(Ordering::Acquire) {
            break;
        }
        if outputs.changed {
            thread::sleep(SETTLE);
            if stopped.load(Ordering::Acquire) {
                break;
            }
            queue
                .roundtrip(&mut outputs)
                .map_err(|error| error.to_string())?;
            outputs.changed = false;
            wake();
        }
    }
    outputs.destroy_all();
    Ok(())
}

pub(super) fn rects(monitor: &MonitorHandle) -> Option<(DisplayRect, Option<DisplayRect>)> {
    let position = monitor.position()?;
    let size = monitor.current_video_mode()?.size();
    Some((
        DisplayRect {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        },
        None,
    ))
}

struct Outputs {
    manager: Option<ZxdgOutputManagerV1>,
    bound: HashMap<u32, (WlOutput, Option<ZxdgOutputV1>)>,
    changed: bool,
}

impl Outputs {
    fn watch(
        &mut self,
        registry: &WlRegistry,
        name: u32,
        version: u32,
        handle: &QueueHandle<Self>,
    ) {
        let output = registry.bind::<WlOutput, _, _>(name, version.min(OUTPUT_VERSION), handle, ());
        let xdg = self
            .manager
            .as_ref()
            .map(|manager| manager.get_xdg_output(&output, handle, ()));
        if let Some((old_output, old_xdg)) = self.bound.insert(name, (output, xdg)) {
            if let Some(old_xdg) = old_xdg {
                old_xdg.destroy();
            }
            if old_output.version() >= 3 {
                old_output.release();
            }
        }
        self.changed = true;
    }

    fn remove(&mut self, name: u32) {
        if let Some((output, xdg)) = self.bound.remove(&name) {
            if let Some(xdg) = xdg {
                xdg.destroy();
            }
            if output.version() >= 3 {
                output.release();
            }
            self.changed = true;
        }
    }

    fn destroy_all(&mut self) {
        for (_, (output, xdg)) in self.bound.drain() {
            if let Some(xdg) = xdg {
                xdg.destroy();
            }
            if output.version() >= 3 {
                output.release();
            }
        }
        if let Some(manager) = self.manager.take() {
            manager.destroy();
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Outputs {
    fn event(
        outputs: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == WlOutput::interface().name => {
                outputs.watch(registry, name, version, handle);
            }
            wl_registry::Event::GlobalRemove { name } => outputs.remove(name),
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, ()> for Outputs {
    fn event(
        outputs: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_output::Event::Done) {
            outputs.changed = true;
        }
    }
}

impl Dispatch<ZxdgOutputV1, ()> for Outputs {
    fn event(
        outputs: &mut Self,
        _: &ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, zxdg_output_v1::Event::Done) {
            outputs.changed = true;
        }
    }
}

delegate_noop!(Outputs: ignore ZxdgOutputManagerV1);
delegate_noop!(Outputs: ignore WlCallback);
