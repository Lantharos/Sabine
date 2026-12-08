use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, mpsc};

use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ButtonSource, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowAttributes, WindowId};

use super::Notice;
use super::raster::Raster;
use crate::card::{self, CardLayout, Content, Interaction, Part, Placement, Rect};
use crate::look::{Look, Scheme, Style};
use crate::{diagnostics, palette::Theme};

const DETAILS_LABEL: &str = "Details";
const DETAILS_HEIGHT: f32 = 160.0;
const DETAILS_WIDTH: f32 = 440.0;
const DETAILS_INSET: f32 = 12.0;
const SCROLL_STEP: f32 = 36.0;

/// What a notice window ends with: the button people chose, or none when
/// they closed it.
type Outcome = Arc<Mutex<Result<Option<usize>, String>>>;

pub(super) struct NoticeWindow {
    notice: Notice,
    look: Look,
    width: f32,
    theme: Theme,
    raster: Raster,
    window: Option<Arc<dyn Window>>,
    context: Option<Context<Arc<dyn Window>>>,
    surface: Option<Surface<Arc<dyn Window>, Arc<dyn Window>>>,
    layout: Option<CardLayout>,
    interaction: Interaction,
    modifiers: ModifiersState,
    details_open: bool,
    scroll: f32,
    max_scroll: f32,
    logs_opened: Option<mpsc::Receiver<Result<(), String>>>,
    outcome: Outcome,
    proxy: EventLoopProxy,
}

impl NoticeWindow {
    pub(super) fn run(notice: Notice) -> Result<Option<usize>, String> {
        let event_loop = EventLoop::new().map_err(|error| error.to_string())?;
        let proxy = event_loop.create_proxy();
        let outcome = Arc::new(Mutex::new(Ok(None)));
        let look = Look::current();
        let width = look.style(&resting_scheme()).width;
        let width = if notice.details.is_some() {
            width.max(DETAILS_WIDTH)
        } else {
            width
        };
        let interaction = Interaction {
            focus: Some(Part::Button(notice.default_button)),
            ..Interaction::default()
        };
        let window = Self {
            notice,
            look,
            width,
            theme: Theme::follow(proxy.clone()),
            raster: Raster::new(),
            window: None,
            context: None,
            surface: None,
            layout: None,
            interaction,
            modifiers: ModifiersState::empty(),
            details_open: false,
            scroll: 0.0,
            max_scroll: 0.0,
            logs_opened: None,
            outcome: Arc::clone(&outcome),
            proxy,
        };
        event_loop
            .run_app(Box::new(window))
            .map_err(|error| error.to_string())?;
        let outcome = outcome.lock().map_err(|error| error.to_string())?;
        outcome.clone()
    }

    fn lay_out(&mut self, style: &Style) -> CardLayout {
        let placement = Placement::Window { width: self.width };
        let content = content(&self.notice, self.details_open);
        CardLayout::new(&content, style, &mut self.raster, placement)
    }

    fn style(&self, window: &dyn Window) -> Style {
        self.look.style(&self.theme.scheme(window))
    }

    fn create_window(&mut self, event_loop: &dyn ActiveEventLoop) -> Result<(), String> {
        let style = self.look.style(&resting_scheme());
        let height = self.lay_out(&style).height();
        let attributes = WindowAttributes::default()
            .with_title(&self.notice.title)
            .with_surface_size(LogicalSize::new(f64::from(self.width), f64::from(height)))
            .with_resizable(false)
            .with_decorations(!self.look.frameless());
        let attributes = (self.notice.icon)(attributes);
        let window: Arc<dyn Window> = Arc::from(
            event_loop
                .create_window(attributes)
                .map_err(|error| error.to_string())?,
        );
        let context = Context::new(window.clone()).map_err(|error| error.to_string())?;
        let surface = Surface::new(&context, window.clone()).map_err(|error| error.to_string())?;
        self.context = Some(context);
        self.surface = Some(surface);
        self.window = Some(window);
        Ok(())
    }

    fn redraw(&mut self) -> Result<(), String> {
        let Some(window) = self.window.clone() else {
            return Ok(());
        };
        let style = self.style(window.as_ref());
        let layout = self.lay_out(&style);
        let scale = window.scale_factor() as f32;
        let size = window.surface_size();
        let wanted = (layout.height() * scale).round() as u32;
        if wanted.abs_diff(size.height) > 1 {
            let _ = window.request_surface_size(
                LogicalSize::new(f64::from(self.width), f64::from(layout.height())).into(),
            );
        }
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };
        let Some(surface) = self.surface.as_mut() else {
            return Ok(());
        };
        surface
            .resize(width, height)
            .map_err(|error| error.to_string())?;
        let mut buffer = surface.buffer_mut().map_err(|error| error.to_string())?;
        let content = content(&self.notice, self.details_open);
        let mut frame = self
            .raster
            .frame(&mut buffer, (size.width, size.height), scale);
        frame.fill(style.fill);
        card::paint(&mut frame, &style, &content, &layout, &self.interaction);
        if let (Some(rect), Some(details)) = (layout.details, &self.notice.details) {
            let inner = Rect {
                x: rect.x + DETAILS_INSET,
                y: rect.y + DETAILS_INSET * 0.75,
                width: rect.width - DETAILS_INSET * 2.0,
                height: rect.height - DETAILS_INSET * 1.5,
            };
            self.max_scroll =
                frame.scrolled_text(inner, details, &style.mono, style.text, self.scroll);
            self.scroll = self.scroll.min(self.max_scroll);
        }
        buffer.present().map_err(|error| error.to_string())?;
        self.layout = Some(layout);
        Ok(())
    }

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn finish(&self, event_loop: &dyn ActiveEventLoop, outcome: Result<Option<usize>, String>) {
        if let Ok(mut finished) = self.outcome.lock() {
            *finished = outcome;
        }
        event_loop.exit();
    }

    fn activate(&mut self, part: Part, event_loop: &dyn ActiveEventLoop) {
        match part {
            Part::Details => {
                self.details_open = !self.details_open;
                self.scroll = 0.0;
                self.request_redraw();
            }
            Part::Button(index) if Some(index) == self.notice.logs_button => self.open_logs(),
            Part::Button(index) => self.finish(event_loop, Ok(Some(index))),
            Part::Field => {}
        }
    }

    fn open_logs(&mut self) {
        if self.logs_opened.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let proxy = self.proxy.clone();
        match diagnostics::open_logs(move |result| {
            let _ = sender.send(result);
            proxy.wake_up();
        }) {
            Ok(()) => self.logs_opened = Some(receiver),
            Err(error) => self.notice.message = error,
        }
        self.request_redraw();
    }

    /// The parts the keyboard moves between, in the order they show.
    fn focus_order(&self) -> Vec<Part> {
        let Some(layout) = &self.layout else {
            return Vec::new();
        };
        let mut buttons = (0..layout.buttons.len()).collect::<Vec<_>>();
        buttons.sort_by(|a, b| layout.buttons[*a].x.total_cmp(&layout.buttons[*b].x));
        layout
            .details_switch
            .map(|_| Part::Details)
            .into_iter()
            .chain(buttons.into_iter().map(Part::Button))
            .collect()
    }

    fn move_focus(&mut self, forward: bool) {
        let order = self.focus_order();
        if order.is_empty() {
            return;
        }
        let current = order
            .iter()
            .position(|part| Some(*part) == self.interaction.focus)
            .unwrap_or_default();
        let next = if forward {
            (current + 1) % order.len()
        } else {
            (current + order.len() - 1) % order.len()
        };
        self.interaction.focus = Some(order[next]);
        self.interaction.focus_visible = true;
        self.request_redraw();
    }

    fn scroll_by(&mut self, delta: f32) {
        if self.details_open {
            self.scroll = (self.scroll + delta).clamp(0.0, self.max_scroll);
            self.request_redraw();
        }
    }

    fn key(&mut self, key: &Key, repeat: bool, event_loop: &dyn ActiveEventLoop) {
        match key {
            Key::Named(NamedKey::Escape) => self.finish(event_loop, Ok(None)),
            Key::Named(NamedKey::Tab) => self.move_focus(!self.modifiers.shift_key()),
            Key::Named(NamedKey::ArrowLeft) => self.move_focus(false),
            Key::Named(NamedKey::ArrowRight) => self.move_focus(true),
            Key::Named(NamedKey::Enter) if !repeat => {
                let part = self
                    .interaction
                    .focus
                    .unwrap_or(Part::Button(self.notice.default_button));
                self.activate(part, event_loop);
            }
            Key::Character(text) if text == " " && !repeat => {
                if let Some(part) = self.interaction.focus {
                    self.activate(part, event_loop);
                }
            }
            Key::Named(NamedKey::ArrowDown) => self.scroll_by(SCROLL_STEP),
            Key::Named(NamedKey::ArrowUp) => self.scroll_by(-SCROLL_STEP),
            Key::Named(NamedKey::PageDown) => self.scroll_by(DETAILS_HEIGHT),
            Key::Named(NamedKey::PageUp) => self.scroll_by(-DETAILS_HEIGHT),
            Key::Character(text)
                if self.notice.logs_button.is_some()
                    && self.modifiers.control_key()
                    && text.eq_ignore_ascii_case("l") =>
            {
                self.open_logs()
            }
            _ => {}
        }
    }

    fn pointer_at(&mut self, x: f64, y: f64) {
        let scale = self
            .window
            .as_ref()
            .map_or(1.0, |window| window.scale_factor());
        let hovered = self
            .layout
            .as_ref()
            .and_then(|layout| layout.part_at((x / scale) as f32, (y / scale) as f32));
        if hovered != self.interaction.hovered {
            self.interaction.hovered = hovered;
            self.request_redraw();
        }
    }
}

impl ApplicationHandler for NoticeWindow {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Wait);
        if self.window.is_none()
            && let Err(error) = self.create_window(event_loop)
        {
            self.finish(event_loop, Err(error));
        }
    }

    fn proxy_wake_up(&mut self, _event_loop: &dyn ActiveEventLoop) {
        if let Some(result) = self
            .logs_opened
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok())
        {
            self.logs_opened = None;
            if let Err(error) = result {
                self.notice.message = error;
            }
        }
        self.request_redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        _id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => self.finish(event_loop, Ok(None)),
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::Focused(false) => {
                self.interaction.pressed = None;
                self.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.key(&event.logical_key, event.repeat, event_loop);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scale = self
                    .window
                    .as_ref()
                    .map_or(1.0, |window| window.scale_factor());
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * SCROLL_STEP,
                    MouseScrollDelta::PixelDelta(position) => (position.y / scale) as f32,
                    _ => return,
                };
                self.scroll_by(-dy);
            }
            WindowEvent::PointerMoved { position, .. } => self.pointer_at(position.x, position.y),
            WindowEvent::PointerLeft { .. } => {
                self.interaction.hovered = None;
                self.request_redraw();
            }
            WindowEvent::PointerButton {
                state,
                button: ButtonSource::Mouse(MouseButton::Left),
                position,
                ..
            } => {
                self.pointer_at(position.x, position.y);
                let hovered = self.interaction.hovered;
                if state == ElementState::Pressed {
                    self.interaction.pressed = hovered;
                    if let Some(part) = hovered {
                        self.interaction.focus = Some(part);
                    } else if self.look.frameless()
                        && let Some(window) = &self.window
                    {
                        let _ = window.drag_window();
                    }
                } else if let Some(part) = self
                    .interaction
                    .pressed
                    .take()
                    .filter(|part| Some(*part) == hovered)
                {
                    self.activate(part, event_loop);
                }
                self.request_redraw();
            }
            WindowEvent::RedrawRequested
            | WindowEvent::SurfaceResized(_)
            | WindowEvent::ThemeChanged(_)
            | WindowEvent::ScaleFactorChanged { .. } => {
                if let Err(error) = self.redraw() {
                    self.finish(event_loop, Err(error));
                }
            }
            _ => {}
        }
    }
}

fn content(notice: &Notice, details_open: bool) -> Content<'_> {
    Content {
        title: &notice.title,
        message: &notice.message,
        buttons: &notice.buttons,
        default_button: notice.default_button,
        destructive_button: notice.destructive_button,
        field: false,
        details: notice
            .details
            .as_ref()
            .map(|_| (DETAILS_LABEL, details_open.then_some(DETAILS_HEIGHT))),
    }
}

/// The desktop's scheme before its colors are known, which sizes the
/// window: a style's sizes are the same in every scheme.
fn resting_scheme() -> Scheme {
    Scheme {
        dark: false,
        accent: None,
        #[cfg(target_os = "linux")]
        kestrel: None,
    }
}
