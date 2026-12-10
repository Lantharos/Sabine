mod connection;
mod control;
#[cfg(windows)]
mod direct_windows;
mod geometry;
mod launch;
#[cfg(target_os = "linux")]
mod parent;
mod renderer;
#[cfg(target_os = "linux")]
mod wayland;
mod window;

#[cfg(target_os = "linux")]
pub(super) use wayland::{CompositorOutcome, LayerId, WaylandCompositor};

use std::{
    cell::Cell,
    collections::{BTreeSet, VecDeque},
    io::Write,
    sync::{Arc, atomic::AtomicU64, mpsc},
    time::Instant,
};

use sabine_platform::{
    BackdropMaterial, WindowChrome as PlatformWindowChrome, WindowOptions, WindowRegionRect,
    WindowRegions,
};
use winit::{event_loop::EventLoopProxy, window::Window as WinitWindow};

use crate::osr::control::{ControlRelay, ControlWriter};

use crate::SabineWindowChrome;
use crate::osr::transport::IpcStream;
use crate::render::DisplayList;
#[cfg(not(target_os = "linux"))]
use crate::render::GpuRenderer;
#[cfg(target_os = "linux")]
use crate::render::{BgraImage, ImageId};
use sabine_platform::WindowEffect;

use super::config::OsrHostConfig;
use super::socket::SocketReader;
use super::types::{
    ClickMemory, LifecycleState, MouseButtons, OsrHostEvent, PendingResizePaint, SurfaceGeometry,
    TitlebarControl,
};

pub(super) struct OsrNativeHost {
    pub(super) window_id: u32,
    pub(super) closed: bool,
    pub(super) config: OsrHostConfig,
    pub(super) sender: mpsc::SyncSender<OsrHostEvent>,
    pub(super) receiver: mpsc::Receiver<OsrHostEvent>,
    pub(super) proxy: EventLoopProxy,
    /// Declared before `window` so Windows detaches its menu bar before the
    /// window handle is destroyed on drop.
    pub(super) menus: super::ui::menus::app::Menus,
    pub(super) window: Option<Arc<dyn WinitWindow>>,
    #[cfg(not(target_os = "linux"))]
    pub(super) renderer: Option<GpuRenderer>,
    /// Counts the windows this host created, so work started for a window
    /// that is gone is ignored.
    pub(super) window_generation: u64,
    #[cfg(not(target_os = "linux"))]
    pub(super) renderer_starting: bool,
    /// The compositor went away and the window waits for the one that
    /// takes over its display.
    #[cfg(target_os = "linux")]
    pub(super) display_lost: bool,
    #[cfg(not(target_os = "linux"))]
    pub(super) gpu_starts: Vec<std::thread::JoinHandle<()>>,
    #[cfg(target_os = "linux")]
    pub(super) wayland: Option<wayland::WaylandCompositor>,
    #[cfg(target_os = "linux")]
    pub(super) software_surfaces: std::collections::HashMap<ImageId, BgraImage>,
    #[cfg(windows)]
    pub(super) direct_windows: direct_windows::WindowsDirect,
    /// The pages of closed windows, kept until winit has destroyed the window
    /// itself, so the compositor's close animation still shows them.
    #[cfg(target_os = "linux")]
    pub(super) closing_pages: Vec<(winit::window::WindowId, wayland::WaylandCompositor)>,
    /// The app's own Chromium, started if the shared runtime cannot serve
    /// the window being opened.
    #[cfg(target_os = "linux")]
    pub(super) own_browser: Option<(u64, std::process::Command)>,
    #[cfg(target_os = "linux")]
    pub(super) shared_runtime_refused: bool,
    /// Whether the browser being connected was asked of the shared runtime.
    #[cfg(target_os = "linux")]
    pub(super) browser_shared: bool,
    pub(super) effect: Option<WindowEffect>,
    /// The connections whose own Chromium still runs.
    pub(super) running_browsers: Vec<u64>,
    pub(super) socket: Option<IpcStream>,
    pub(super) socket_reader: Option<SocketReader>,
    pub(super) control_writer: Option<Arc<ControlWriter>>,
    pub(super) relay: ControlRelay,
    pub(super) pending_messages: Option<(u64, Arc<crate::osr::message_queue::MessageQueue>)>,
    pub(super) connection_generation: u64,
    pub(super) awaiting_connection: bool,
    pub(super) connection_deadline: Option<Instant>,
    pub(super) recovery_deadline: Option<Instant>,
    pub(super) recoveries: VecDeque<Instant>,
    #[cfg(not(target_os = "linux"))]
    pub(super) gpu_recoveries: VecDeque<Instant>,
    #[cfg(not(target_os = "linux"))]
    pub(super) gpu_reconnect: Option<super::paint::GpuReconnect>,
    /// The graphics adapter Chromium was started on.
    #[cfg(windows)]
    pub(super) browser_adapter: Option<String>,
    pub(super) failure: Option<String>,
    pub(super) surface_size: winit::dpi::PhysicalSize<u32>,
    pub(super) scale_factor: f64,
    pub(super) main_surface: Option<SurfaceGeometry>,
    pub(super) main_load_ready: bool,
    /// The window's graphics device while it has no window.
    #[cfg(not(target_os = "linux"))]
    pub(super) parked_renderer: Option<GpuRenderer>,
    pub(super) overlays: super::paint::Overlays,
    pub(super) display_list: DisplayList,
    #[cfg(target_os = "linux")]
    pub(super) ui_display_list: DisplayList,
    pub(super) page_drag_regions: Vec<WindowRegionRect>,
    pub(super) page_drag_exclusion_regions: Vec<WindowRegionRect>,
    pub(super) hovered_control: Option<TitlebarControl>,
    pub(super) pressed_control: Option<TitlebarControl>,
    pub(super) cursor: super::ui::cursor::CursorState,
    pub(super) modifiers: winit::keyboard::ModifiersState,
    pub(super) mouse: MouseButtons,
    pub(super) touch: super::input::TouchState,
    pub(super) wheel_remainder: super::input::WheelRemainder,
    pub(super) input_latency: Option<super::input::InputLatency>,
    pub(super) last_click: Option<ClickMemory>,
    pub(super) active_click_count: i32,
    pub(super) cursor_x: f32,
    pub(super) cursor_y: f32,
    pub(super) focused: bool,
    pub(super) ime_mode: u32,
    pub(super) ime_cursor_area: (i32, i32, u32, u32),
    pub(super) ime_surrounding: super::types::ImeSurrounding,
    pub(super) ime_preedit: Option<super::types::ImePreedit>,
    #[cfg(target_os = "linux")]
    pub(super) input_panel: super::input::InputPanelState,
    #[cfg(target_os = "linux")]
    pub(super) exported_window: Option<sabine_platform::shell::ParentWindow>,
    #[cfg(target_os = "linux")]
    pub(super) foreign_parent: Option<sabine_platform::shell::ForeignParent>,
    #[cfg(windows)]
    pub(super) touch_keyboard: super::input::TouchKeyboard,
    #[cfg(windows)]
    pub(super) cloaking: super::input::Cloaking,
    #[cfg(target_os = "macos")]
    pub(super) tablet: super::input::Tablet,
    pub(super) occluded: bool,
    pub(super) published_window_state: Option<super::types::WindowState>,
    pub(super) toplevel: super::lifecycle::toplevel::ToplevelState,
    pub(super) square_corners: bool,
    /// How far the page is zoomed. The app's regions are in the page's CSS
    /// pixels, so they grow and shrink with it.
    pub(super) page_zoom: f64,
    pub(super) lifecycle_state: LifecycleState,
    pub(super) last_frame_rate: Cell<Option<u32>>,
    pub(super) freeze_deadline: Option<Instant>,
    pub(super) closing_deadline: Option<Instant>,
    pub(super) pending_resize_paint: Option<PendingResizePaint>,
    pub(super) pending_suspend_at: Option<Instant>,
    pub(super) effect_regions_dirty: bool,
    /// Where a see-through window is solid, in logical pixels, as of the
    /// last time its regions were updated.
    pub(super) opaque_rects: Vec<WindowRegionRect>,
    pub(super) running_activities: BTreeSet<String>,
    pub(super) page_media_playing: bool,
    pub(super) presented: bool,
    pub(super) main_frame_presented: bool,
    pub(super) loading: Option<super::types::NativeLoading>,
    pub(super) loading_fade: Option<super::types::LoadingFade>,
    /// When the page asked to hold back its first frame until it is ready.
    pub(super) reveal_held_since: Option<Instant>,
    pub(super) tooltip: Option<super::types::NativeTooltip>,
    pub(super) popup_menu: Option<super::ui::menus::popup::PopupMenu>,
    pub(super) permissions: super::page::PagePermissions,
    pub(super) permission_prompt: Option<super::ui::dialogs::permission_prompt::PermissionPrompt>,
    pub(super) sheets: super::ui::dialogs::sheet::Sheets,
    #[cfg(target_os = "linux")]
    pub(super) pending_activation_token: Option<winit::window::ActivationToken>,
    pub(super) drag: super::input::DragState,
    pub(super) shortcuts: super::input::ShortcutInhibition,
    /// CEF exited with process-singleton handoff (code 24). The existing
    /// browser process owns this window's OSR endpoint; keep listening.
    pub(super) cef_handed_off: bool,
    /// Deadline for the primary CEF process to connect after exit-24 handoff.
    pub(super) handoff_deadline: Option<Instant>,
    /// When a browser of another Sabine version connected, while the
    /// window waits to hear whether its own Chromium handed the window off.
    pub(super) incompatible_since: Option<Instant>,
    #[cfg(target_os = "macos")]
    pub(super) surface_broker: Option<crate::osr::accel::SurfaceBroker>,
    pub(super) media: crate::media::MediaHost,
    pub(super) accessibility: super::accessibility::Accessibility,
    pub(super) clipboard: Option<crate::clipboard::SystemClipboard>,
    #[cfg(target_os = "linux")]
    pub(super) placement: Option<sabine_platform::WindowPlacement>,
    #[cfg(target_os = "linux")]
    pub(super) compositor: sabine_platform::CompositorSupport,
    #[cfg(target_os = "linux")]
    pub(super) memory: Option<crate::window::restore::WindowMemory>,
    pub(super) title: super::lifecycle::controls::WindowTitle,
    pub(super) appearance: Arc<sabine_platform::AppearanceWatcher>,
    pub(super) published_appearance: Option<(sabine_platform::Appearance, BackdropMaterial)>,
    pub(super) displays: super::page::Displays,
    pub(super) notifier: Option<sabine_platform::Notifier>,
    #[cfg(target_os = "windows")]
    pub(super) taskbar: super::ui::taskbar::TaskbarButton,
    pub(super) printing: super::print::Printing,
    #[cfg(target_os = "linux")]
    pub(super) paste_gesture: Option<Instant>,
    pub(super) software_paint: bool,
    pub(super) accelerated_launch: bool,
}

pub(super) struct SharedHostServices {
    pub(super) proxy: EventLoopProxy,
    pub(super) appearance: Arc<sabine_platform::AppearanceWatcher>,
    pub(super) display_generation: Arc<AtomicU64>,
}

impl OsrNativeHost {
    pub(super) fn new(
        window_id: u32,
        config: OsrHostConfig,
        relay: ControlRelay,
        sender: mpsc::SyncSender<OsrHostEvent>,
        receiver: mpsc::Receiver<OsrHostEvent>,
        shared: SharedHostServices,
    ) -> Self {
        let SharedHostServices {
            proxy,
            appearance,
            display_generation,
        } = shared;
        #[cfg(target_os = "linux")]
        let memory = crate::osr::host::page::window_memory(&config);
        let input_latency = super::input::InputLatency::traced(&config);
        let permissions = super::page::PagePermissions::new(config.app_id.as_deref());
        let surface_size = winit::dpi::PhysicalSize::new(config.width, config.height);
        let visible = config.visible;
        let splash = config.splash;
        #[cfg(target_os = "linux")]
        let software_paint = !sabine_runtime::runtime_version_at_least(
            &config.runtime_dir,
            &sabine_runtime::MIN_LINUX_SHARED_TEXTURE_CEF,
        );
        #[cfg(not(target_os = "linux"))]
        let software_paint = false;
        let focused = visible && config.active;
        let lifecycle_state = if visible {
            LifecycleState::Active
        } else {
            LifecycleState::Suspended
        };
        let title = super::lifecycle::controls::WindowTitle::new(Arc::clone(&config.title));
        let displays = super::page::Displays::new(display_generation);
        Self {
            window_id,
            closed: false,
            config,
            sender,
            receiver,
            proxy,
            window: None,
            #[cfg(not(target_os = "linux"))]
            renderer: None,
            window_generation: 0,
            #[cfg(not(target_os = "linux"))]
            renderer_starting: false,
            #[cfg(target_os = "linux")]
            display_lost: false,
            #[cfg(not(target_os = "linux"))]
            gpu_starts: Vec::new(),
            #[cfg(target_os = "linux")]
            wayland: None,
            #[cfg(target_os = "linux")]
            software_surfaces: std::collections::HashMap::new(),
            #[cfg(windows)]
            direct_windows: direct_windows::WindowsDirect::default(),
            #[cfg(target_os = "linux")]
            closing_pages: Vec::new(),
            #[cfg(target_os = "linux")]
            own_browser: None,
            #[cfg(target_os = "linux")]
            shared_runtime_refused: false,
            #[cfg(target_os = "linux")]
            browser_shared: false,
            effect: None,
            running_browsers: Vec::new(),
            socket: None,
            socket_reader: None,
            control_writer: None,
            relay,
            pending_messages: None,
            connection_generation: 0,
            awaiting_connection: false,
            connection_deadline: None,
            recovery_deadline: None,
            recoveries: VecDeque::new(),
            #[cfg(not(target_os = "linux"))]
            gpu_recoveries: VecDeque::new(),
            #[cfg(not(target_os = "linux"))]
            gpu_reconnect: None,
            #[cfg(windows)]
            browser_adapter: None,
            failure: None,
            surface_size,
            scale_factor: 1.0,
            main_surface: None,
            main_load_ready: false,
            #[cfg(not(target_os = "linux"))]
            parked_renderer: None,
            overlays: Default::default(),
            display_list: DisplayList::default(),
            #[cfg(target_os = "linux")]
            ui_display_list: DisplayList::default(),
            page_drag_regions: Vec::new(),
            page_drag_exclusion_regions: Vec::new(),
            hovered_control: None,
            pressed_control: None,
            cursor: Default::default(),
            modifiers: Default::default(),
            mouse: MouseButtons::default(),
            touch: Default::default(),
            wheel_remainder: Default::default(),
            input_latency,
            last_click: None,
            active_click_count: 1,
            cursor_x: 0.0,
            cursor_y: 0.0,
            focused,
            ime_mode: 1,
            ime_cursor_area: (0, 0, 1, 24),
            ime_surrounding: Default::default(),
            ime_preedit: None,
            #[cfg(target_os = "linux")]
            input_panel: Default::default(),
            #[cfg(target_os = "linux")]
            exported_window: None,
            #[cfg(target_os = "linux")]
            foreign_parent: None,
            #[cfg(windows)]
            touch_keyboard: Default::default(),
            #[cfg(windows)]
            cloaking: Default::default(),
            #[cfg(target_os = "macos")]
            tablet: Default::default(),
            occluded: false,
            published_window_state: None,
            toplevel: Default::default(),
            square_corners: false,
            page_zoom: 1.0,
            lifecycle_state,
            last_frame_rate: Cell::new(None),
            freeze_deadline: None,
            closing_deadline: None,
            pending_resize_paint: None,
            pending_suspend_at: None,
            effect_regions_dirty: false,
            opaque_rects: Vec::new(),
            running_activities: BTreeSet::new(),
            page_media_playing: false,
            presented: false,
            main_frame_presented: false,
            loading: visible.then(|| super::types::NativeLoading::new(splash)),
            loading_fade: None,
            reveal_held_since: None,
            tooltip: None,
            popup_menu: None,
            permissions,
            permission_prompt: None,
            sheets: Default::default(),
            menus: Default::default(),
            #[cfg(target_os = "linux")]
            pending_activation_token: None,
            drag: Default::default(),
            shortcuts: Default::default(),
            cef_handed_off: false,
            handoff_deadline: None,
            incompatible_since: None,
            #[cfg(target_os = "macos")]
            surface_broker: None,
            media: Default::default(),
            accessibility: Default::default(),
            clipboard: None,
            #[cfg(target_os = "linux")]
            placement: None,
            #[cfg(target_os = "linux")]
            compositor: Default::default(),
            #[cfg(target_os = "linux")]
            memory,
            title,
            displays,
            appearance,
            published_appearance: None,
            notifier: None,
            #[cfg(target_os = "windows")]
            taskbar: Default::default(),
            printing: Default::default(),
            #[cfg(target_os = "linux")]
            paste_gesture: None,
            software_paint,
            accelerated_launch: false,
        }
    }

    pub(in crate::osr::host) fn emit_parent_line(&self, line: &str) {
        let mut output = std::io::stdout().lock();
        let _ =
            crate::bridge::frame::Frame::write_for_window(&mut output, self.window_id, line, None);
        let _ = output.flush();
    }

    pub(in crate::osr::host) fn emit_parent_frame(&self, frame: &crate::bridge::frame::Frame) {
        let mut output = std::io::stdout().lock();
        let _ = crate::bridge::frame::Frame::write_for_window(
            &mut output,
            self.window_id,
            &frame.line,
            frame.body.as_deref(),
        );
        let _ = output.flush();
    }

    pub(super) fn window_options(&self) -> WindowOptions {
        WindowOptions {
            title: self.config.title.to_string(),
            width: self.config.width,
            height: self.config.height,
            min_width: self.config.min_width,
            min_height: self.config.min_height,
            chrome: platform_chrome(self.config.chrome),
            resizable: self.config.resizable,
            visible: self.config.visible,
            active: self.config.active,
            always_on_top: self.config.always_on_top,
            transparent: self.config.transparent,
            background_effect: self.config.background_effect,
            backdrop: self.config.backdrop,
            regions: self.regions(),
            overlay: self.config.overlay.is_some(),
        }
    }

    /// Whether the window's corners are rounded: only while it floats and the
    /// app didn't ask for square corners.
    pub(super) fn rounds_corners(&self) -> bool {
        self.toplevel.floating() && !self.square_corners
    }

    /// The app's regions at the page's zoom, with square corners unless the
    /// window rounds them.
    pub(super) fn regions(&self) -> WindowRegions {
        let mut regions = self.config.regions.zoomed(self.page_zoom);
        // Overlays let the pointer through. Wayland does that with an empty
        // input region; Windows and macOS turn off hit testing instead, and
        // on Windows the input region is the window's shape, which an overlay
        // may want for its own outline.
        if cfg!(target_os = "linux") && self.config.overlay.is_some() {
            regions.input = Some(sabine_platform::WindowRegion::empty());
        }
        if self.rounds_corners() {
            regions
        } else {
            regions.squared()
        }
    }
}

pub(super) fn platform_chrome(chrome: SabineWindowChrome) -> PlatformWindowChrome {
    match chrome {
        SabineWindowChrome::System => PlatformWindowChrome::System,
        SabineWindowChrome::Sabine => PlatformWindowChrome::Sabine,
        SabineWindowChrome::Frameless => PlatformWindowChrome::Frameless,
    }
}

pub(super) fn present_window(window: &Arc<dyn WinitWindow>) {
    window.set_visible(true);
    window.set_minimized(false);
    window.focus_window();
    window.request_redraw();
}
