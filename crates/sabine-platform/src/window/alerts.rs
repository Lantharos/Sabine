//! Alerts the Kestrel compositor draws, through `kestrel_alert_v1`: on a
//! window, or on their own for a process without one.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use wayland_client::protocol::wl_callback::WlCallback;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use winit::window::Window;

use crate::linux::kestrel_alert::{
    kestrel_alert_manager_v1::KestrelAlertManagerV1,
    kestrel_alert_v1::{self, KestrelAlertV1},
};
use crate::linux::wayland::Client;

/// What a Kestrel alert says and offers.
pub struct KestrelAlert<'a> {
    pub title: &'a str,
    pub message: &'a str,
    pub buttons: Vec<(&'a str, KestrelAlertRole)>,
    /// The field's text and placeholder, for an alert that asks for a line
    /// of text.
    pub field: Option<(&'a str, &'a str)>,
    pub details: Option<&'a str>,
}

impl KestrelAlert<'_> {
    /// Asks Kestrel for the alert standing on its own, for a process without
    /// a window, and waits for its answer. `None` when the compositor draws
    /// no alerts.
    pub fn ask_alone(&self) -> Option<KestrelAnswer> {
        let client = Client::connect_to_env().ok()?;
        let mut queue = client.connection.new_event_queue::<Asked>();
        let manager = client
            .globals
            .bind::<KestrelAlertManagerV1, _, _>(&queue.handle(), 1..=1, ())
            .ok()?;
        let alert = manager.get_alert(None, &queue.handle(), ());
        self.describe(&alert);
        alert.show();
        let mut asked = Asked(None);
        while asked.0.is_none() {
            queue.blocking_dispatch(&mut asked).ok()?;
        }
        alert.destroy();
        manager.destroy();
        client.flush();
        asked.0
    }

    fn describe(&self, alert: &KestrelAlertV1) {
        alert.set_title(self.title.to_owned());
        alert.set_message(self.message.to_owned());
        for (label, role) in &self.buttons {
            alert.add_button((*label).to_owned(), protocol_role(*role));
        }
        if let Some((text, placeholder)) = self.field {
            alert.set_field(text.to_owned(), placeholder.to_owned());
        }
        if let Some(details) = self.details {
            alert.set_details(details.to_owned());
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KestrelAlertRole {
    Normal,
    Default,
    Cancel,
    Destructive,
}

/// How an alert was answered: the button picked and the field's text, or
/// `None` when it went away unanswered.
pub type KestrelAnswer = Option<(usize, String)>;

type Answered = Arc<dyn Fn(u64, KestrelAnswer) + Send + Sync>;

/// Kestrel's alerts for one window, answered on a queue of their own that a
/// thread dispatches, since nothing else wakes the window when someone
/// answers.
pub struct KestrelAlerts {
    manager: KestrelAlertManagerV1,
    toplevel: XdgToplevel,
    handle: QueueHandle<Answers>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    client: Client,
}

/// An alert on the screen, taken down without an answer when it is dropped
/// before Kestrel answers it.
pub struct ShownAlert {
    alert: KestrelAlertV1,
    connection: Connection,
}

struct Answers {
    answered: Answered,
}

impl KestrelAlerts {
    /// Kestrel's alerts for `window`, or `None` when its compositor draws
    /// none. `answered` hears each alert's id and answer, on the thread
    /// that dispatches them.
    pub fn new(
        window: &dyn Window,
        answered: impl Fn(u64, KestrelAnswer) + Send + Sync + 'static,
    ) -> Option<Self> {
        let client = Client::connect(window).ok()?;
        let toplevel = client.toplevel(window).ok()?;
        let mut queue = client.connection.new_event_queue::<Answers>();
        let handle = queue.handle();
        let manager = client
            .globals
            .bind::<KestrelAlertManagerV1, _, _>(&handle, 1..=1, ())
            .ok()?;
        let mut answers = Answers {
            answered: Arc::new(answered),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("sabine-alerts".into())
            .spawn(move || {
                while !stopped.load(Ordering::Acquire)
                    && queue.blocking_dispatch(&mut answers).is_ok()
                {}
            })
            .ok()?;
        Some(Self {
            manager,
            toplevel,
            handle,
            stop,
            thread: Some(thread),
            client,
        })
    }

    /// Shows `alert` as a sheet on the window, below a titlebar the window
    /// draws itself `titlebar_height` tall, or on its own when `standalone`.
    pub fn show(
        &self,
        id: u64,
        alert: &KestrelAlert,
        standalone: bool,
        titlebar_height: Option<u32>,
    ) -> ShownAlert {
        let parent = (!standalone).then_some(&self.toplevel);
        let shown = self.manager.get_alert(parent, &self.handle, id);
        alert.describe(&shown);
        if let Some(height) = titlebar_height.filter(|_| !standalone) {
            shown.set_titlebar_height(height);
        }
        shown.show();
        self.client.flush();
        ShownAlert {
            alert: shown,
            connection: self.client.connection.clone(),
        }
    }
}

impl Drop for KestrelAlerts {
    /// Wakes the thread with a sync of its own queue so it sees it should
    /// stop.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.manager.destroy();
        self.client.connection.display().sync(&self.handle, ());
        self.client.flush();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for ShownAlert {
    fn drop(&mut self) {
        self.alert.destroy();
        let _ = self.connection.flush();
    }
}

fn protocol_role(role: KestrelAlertRole) -> kestrel_alert_v1::Role {
    match role {
        KestrelAlertRole::Normal => kestrel_alert_v1::Role::Normal,
        KestrelAlertRole::Default => kestrel_alert_v1::Role::Default,
        KestrelAlertRole::Cancel => kestrel_alert_v1::Role::Cancel,
        KestrelAlertRole::Destructive => kestrel_alert_v1::Role::Destructive,
    }
}

impl Dispatch<KestrelAlertV1, u64> for Answers {
    fn event(
        answers: &mut Self,
        _: &KestrelAlertV1,
        event: kestrel_alert_v1::Event,
        id: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        (answers.answered)(*id, answer(event));
    }
}

/// The answer to an alert asked without a window, once Kestrel sends it.
struct Asked(Option<KestrelAnswer>);

impl Dispatch<KestrelAlertV1, ()> for Asked {
    fn event(
        asked: &mut Self,
        _: &KestrelAlertV1,
        event: kestrel_alert_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        asked.0 = Some(answer(event));
    }
}

fn answer(event: kestrel_alert_v1::Event) -> KestrelAnswer {
    match event {
        kestrel_alert_v1::Event::Chosen { index, field } => Some((index as usize, field)),
        kestrel_alert_v1::Event::Cancelled => None,
    }
}

delegate_noop!(Answers: ignore KestrelAlertManagerV1);
delegate_noop!(Asked: ignore KestrelAlertManagerV1);
delegate_noop!(Answers: ignore WlCallback);
