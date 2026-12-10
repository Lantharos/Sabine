use softbuffer::{Context, Surface};
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::{Window, WindowAttributes, WindowId},
};

use crate::IconHook;
use crate::palette::Theme;

const WIDTH: u32 = 480;
const HEIGHT: u32 = 148;
const MIN_PROGRESS_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Default)]
pub struct ProgressState {
    message: String,
    fraction: Option<f32>,
    done: Option<Result<(), String>>,
    dirty: bool,
    cancelled: bool,
    ui_error: Option<String>,
}

pub enum ProgressOutcome {
    Complete,
    Cancelled,
    Failed(String),
}

pub fn run_progress_window(
    title: &str,
    icon: IconHook,
    work: impl FnOnce(Arc<Mutex<ProgressState>>, EventLoopProxy) + Send + 'static,
) -> Result<ProgressOutcome, String> {
    let event_loop = EventLoop::new().map_err(|error| error.to_string())?;
    let proxy = event_loop.create_proxy();
    let state = Arc::new(Mutex::new(ProgressState {
        message: title.to_string(),
        dirty: true,
        ..ProgressState::default()
    }));
    let worker_state = Arc::clone(&state);
    let worker_proxy = proxy.clone();
    thread::spawn(move || work(worker_state, worker_proxy));

    let app = ProgressApp {
        state: Arc::clone(&state),
        window: None,
        context: None,
        surface: None,
        title: title.to_string(),
        icon,
        theme: Theme::follow(proxy),
        last_paint: None,
        surface_size: None,
    };
    event_loop
        .run_app(Box::new(app))
        .map_err(|error| error.to_string())?;

    let guard = state.lock().map_err(|error| error.to_string())?;
    if let Some(error) = &guard.ui_error {
        return Err(error.clone());
    }
    if guard.cancelled {
        return Ok(ProgressOutcome::Cancelled);
    }
    Ok(match &guard.done {
        Some(Ok(())) => ProgressOutcome::Complete,
        Some(Err(error)) => ProgressOutcome::Failed(error.clone()),
        None => ProgressOutcome::Cancelled,
    })
}

/// Wakes the window only when it has painted every earlier update; the window
/// paints the latest one no sooner than `MIN_PROGRESS_INTERVAL` after the last.
pub fn set_progress(
    state: &Mutex<ProgressState>,
    proxy: &EventLoopProxy,
    message: impl Into<String>,
    fraction: Option<f32>,
) {
    let Ok(mut guard) = state.lock() else {
        return;
    };
    guard.message = message.into();
    guard.fraction = fraction;
    let painted = !std::mem::replace(&mut guard.dirty, true);
    drop(guard);
    if painted {
        proxy.wake_up();
    }
}

pub fn finish(state: &Mutex<ProgressState>, proxy: &EventLoopProxy, result: Result<(), String>) {
    if let Ok(mut guard) = state.lock() {
        guard.done = Some(result);
        guard.dirty = true;
    }
    proxy.wake_up();
}

struct ProgressApp {
    state: Arc<Mutex<ProgressState>>,
    window: Option<Arc<dyn Window>>,
    context: Option<Context<Arc<dyn Window>>>,
    surface: Option<Surface<Arc<dyn Window>, Arc<dyn Window>>>,
    surface_size: Option<(NonZeroU32, NonZeroU32)>,
    title: String,
    icon: IconHook,
    theme: Theme,
    last_paint: Option<Instant>,
}

impl ApplicationHandler for ProgressApp {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Wait);
        self.resumed(event_loop);
    }

    fn resumed(&mut self, event_loop: &dyn ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Wait);
        if self.window.is_some() {
            return;
        }
        let attributes = WindowAttributes::default()
            .with_title(&self.title)
            .with_surface_size(LogicalSize::new(f64::from(WIDTH), f64::from(HEIGHT)))
            .with_resizable(false)
            .with_decorations(true);
        let attributes = (self.icon)(attributes);
        let window: Arc<dyn Window> = match event_loop.create_window(attributes) {
            Ok(window) => Arc::from(window),
            Err(error) => {
                self.ui_failed(format!("failed to open Sabine setup window: {error}"));
                event_loop.exit();
                return;
            }
        };
        let context = match Context::new(window.clone()) {
            Ok(context) => context,
            Err(error) => {
                self.ui_failed(format!("failed to create Sabine setup context: {error}"));
                event_loop.exit();
                return;
            }
        };
        let surface = match Surface::new(&context, window.clone()) {
            Ok(surface) => surface,
            Err(error) => {
                self.ui_failed(format!("failed to create Sabine setup surface: {error}"));
                event_loop.exit();
                return;
            }
        };
        self.context = Some(context);
        self.surface = Some(surface);
        self.window = Some(window);
        self.paint(event_loop, true);
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        _id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                if let Ok(mut state) = self.state.lock() {
                    state.cancelled = state.done.is_none();
                }
                event_loop.exit();
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == winit::event::ElementState::Pressed
                    && matches!(
                        event.logical_key,
                        winit::keyboard::Key::Named(
                            winit::keyboard::NamedKey::Escape | winit::keyboard::NamedKey::Enter
                        )
                    )
                    && self.state.lock().is_ok_and(|state| state.done.is_some()) =>
            {
                event_loop.exit()
            }
            WindowEvent::RedrawRequested => self.paint(event_loop, false),
            WindowEvent::SurfaceResized(_) | WindowEvent::ThemeChanged(_) => {
                self.paint(event_loop, true)
            }
            _ => {}
        }
    }

    fn new_events(&mut self, event_loop: &dyn ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            event_loop.set_control_flow(ControlFlow::Wait);
            self.paint(event_loop, false);
        }
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        let Ok((done, dirty)) = self
            .state
            .lock()
            .map(|state| (state.done.is_some(), state.dirty))
        else {
            return;
        };
        if done {
            event_loop.exit();
            return;
        }
        let due = self
            .last_paint
            .map(|painted| painted + MIN_PROGRESS_INTERVAL)
            .filter(|due| dirty && *due > Instant::now());
        match due {
            Some(due) => event_loop.set_control_flow(ControlFlow::WaitUntil(due)),
            None => self.paint(event_loop, true),
        }
    }
}

impl ProgressApp {
    fn ui_failed(&self, message: String) {
        if let Ok(mut state) = self.state.lock() {
            state.ui_error = Some(message);
        }
    }

    fn paint(&mut self, event_loop: &dyn ActiveEventLoop, force: bool) {
        if let Err(error) = self.present(force) {
            self.ui_failed(format!("could not display Sabine setup: {error}"));
            event_loop.exit();
        }
    }

    fn present(&mut self, force: bool) -> Result<(), String> {
        let Some(window) = &self.window else {
            return Ok(());
        };
        let Some(surface) = self.surface.as_mut() else {
            return Ok(());
        };
        let (message, fraction, dirty) = match self.state.lock() {
            Ok(mut guard) => {
                let dirty = guard.dirty;
                guard.dirty = false;
                (guard.message.clone(), guard.fraction, dirty)
            }
            Err(error) => return Err(error.to_string()),
        };
        if !force && !dirty {
            return Ok(());
        }
        self.last_paint = Some(Instant::now());

        let status = if message.is_empty() {
            self.title.as_str()
        } else {
            message.as_str()
        };

        let size = window.surface_size();
        let width = size.width.max(1);
        let height = size.height.max(1);
        let Ok(width_nz) = NonZeroU32::try_from(width) else {
            return Ok(());
        };
        let Ok(height_nz) = NonZeroU32::try_from(height) else {
            return Ok(());
        };
        if self.surface_size != Some((width_nz, height_nz)) {
            surface
                .resize(width_nz, height_nz)
                .map_err(|error| error.to_string())?;
            self.surface_size = Some((width_nz, height_nz));
        }
        let palette = self.theme.palette(window.as_ref());
        let mut buffer = surface.buffer_mut().map_err(|error| error.to_string())?;
        buffer.fill(palette.background);

        let scale = (width as f32 / WIDTH as f32).max(1.0);
        let pad = (20.0 * scale) as i32;
        let bar_y = (height as i32 * 2) / 3;
        let bar_h = (10.0 * scale).round().max(6.0) as i32;
        let bar_w = width as i32 - pad * 2;
        fill_rect(
            &mut buffer,
            (width, height),
            (pad, bar_y, bar_w, bar_h),
            palette.track,
        );
        let filled = (fraction.unwrap_or(0.0).clamp(0.0, 1.0) * bar_w as f32).round() as i32;
        if filled > 0 {
            fill_rect(
                &mut buffer,
                (width, height),
                (pad, bar_y, filled, bar_h),
                palette.primary,
            );
        }

        draw_text(
            &mut buffer,
            (width, height),
            (pad, pad + (8.0 * scale) as i32),
            status,
            palette.text,
            scale,
        );
        if let Some(value) = fraction {
            draw_text(
                &mut buffer,
                (width, height),
                (pad, bar_y - (22.0 * scale) as i32),
                &format!("{}%", (value.clamp(0.0, 1.0) * 100.0).round() as u8),
                palette.muted,
                scale,
            );
        }

        buffer.present().map_err(|error| error.to_string())
    }
}

pub(crate) fn fill_rect(
    buffer: &mut [u32],
    surface: (u32, u32),
    rect: (i32, i32, i32, i32),
    color: u32,
) {
    let (width, height) = surface;
    let (x, y, w, h) = rect;
    let x0 = x.max(0) as u32;
    let y0 = y.max(0) as u32;
    let x1 = ((x + w).max(0) as u32).min(width);
    let y1 = ((y + h).max(0) as u32).min(height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let span = (x1 - x0) as usize;
    for py in y0..y1 {
        let start = (py * width + x0) as usize;
        buffer[start..start + span].fill(color);
    }
}

fn draw_text(
    buffer: &mut [u32],
    surface: (u32, u32),
    position: (i32, i32),
    text: &str,
    color: u32,
    scale: f32,
) {
    thread_local! {
        static TEXT_RENDERER: std::cell::RefCell<crate::text::RasterText> =
            std::cell::RefCell::new(crate::text::RasterText::new());
    }
    TEXT_RENDERER.with(|renderer| {
        renderer.borrow_mut().draw_wrapped(
            buffer,
            surface,
            (
                position.0,
                position.1,
                surface.0.saturating_sub(position.0.max(0) as u32 + 20),
                surface.1.saturating_sub(position.1.max(0) as u32),
            ),
            text,
            13.0 * scale,
            [
                ((color >> 16) & 255) as u8,
                ((color >> 8) & 255) as u8,
                (color & 255) as u8,
                255,
            ],
        );
    });
}
