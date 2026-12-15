//! Alerts Kestrel draws for the window, through `kestrel_alert_v1`, in place
//! of the sheets Sabine draws itself.

use std::sync::mpsc;

use sabine_platform::shell::Window;
use sabine_platform::{KestrelAlert, KestrelAlertRole, KestrelAlerts, KestrelAnswer, ShownAlert};

use super::{SheetOrigin, SheetRequest};
use crate::osr::host::native::OsrNativeHost;
use crate::window::SabineWindowChrome;
use crate::{AlertAnswer, AlertRole};

/// The window's way to Kestrel's alerts, while it has a window on Kestrel,
/// and the alerts Kestrel shows or keeps waiting for it.
#[derive(Default)]
pub(in crate::osr::host) struct KestrelSheets {
    alerts: Option<KestrelAlerts>,
    answers: Option<mpsc::Receiver<(u64, KestrelAnswer)>>,
    shown: Vec<KestrelSheet>,
    next: u64,
}

struct KestrelSheet {
    id: u64,
    request: SheetRequest,
    _alert: ShownAlert,
}

impl KestrelSheets {
    /// Takes down the alerts whose origin is `dropped`, without an answer.
    pub(super) fn drop_where(&mut self, dropped: impl Fn(&SheetOrigin) -> bool) {
        self.shown.retain(|sheet| !dropped(&sheet.request.origin));
    }
}

impl OsrNativeHost {
    /// Hands the window's alerts to Kestrel from now on, when it draws them,
    /// starting with the ones waiting.
    pub(in crate::osr::host) fn attach_kestrel_alerts(&mut self, window: &Window) {
        let (sender, answers) = mpsc::channel();
        let proxy = self.proxy.clone();
        let alerts = KestrelAlerts::new(window, move |id, answer| {
            let _ = sender.send((id, answer));
            proxy.wake_up();
        });
        let kestrel = &mut self.sheets.kestrel;
        kestrel.answers = alerts.as_ref().map(|_| answers);
        kestrel.alerts = alerts;
        self.show_queued_on_kestrel();
    }

    /// Takes the alerts down with the window they hang from, keeping them
    /// for the next window.
    pub(in crate::osr::host) fn put_kestrel_alerts_away(&mut self) {
        let kestrel = &mut self.sheets.kestrel;
        for sheet in kestrel.shown.drain(..).rev() {
            self.sheets.queue.push_front(sheet.request);
        }
        kestrel.answers = None;
        kestrel.alerts = None;
    }

    /// Shows the waiting alerts through Kestrel, which queues them itself.
    /// Returns false when Kestrel draws no alerts for the window.
    pub(super) fn show_queued_on_kestrel(&mut self) -> bool {
        if self.sheets.kestrel.alerts.is_none() {
            return false;
        }
        let titlebar_height = self.alert_titlebar_height();
        while let Some(request) = self.sheets.queue.pop_front() {
            let kestrel = &mut self.sheets.kestrel;
            let Some(alerts) = &kestrel.alerts else {
                break;
            };
            kestrel.next += 1;
            let alert = &request.alert;
            let shown = alerts.show(
                kestrel.next,
                &KestrelAlert {
                    title: &alert.title,
                    message: &alert.message,
                    buttons: alert
                        .buttons
                        .iter()
                        .map(|button| (button.label.as_str(), kestrel_role(button.role)))
                        .collect(),
                    field: alert
                        .field
                        .as_ref()
                        .map(|field| (field.value.as_str(), field.placeholder.as_str())),
                    details: alert.details.as_deref(),
                },
                request.standalone,
                titlebar_height,
            );
            kestrel.shown.push(KestrelSheet {
                id: kestrel.next,
                request,
                _alert: shown,
            });
        }
        true
    }

    /// Hands on the answers Kestrel sent.
    pub(in crate::osr::host) fn deliver_kestrel_answers(&mut self) {
        let Some(answers) = &self.sheets.kestrel.answers else {
            return;
        };
        let answered = answers.try_iter().collect::<Vec<_>>();
        for (id, answer) in answered {
            let shown = &mut self.sheets.kestrel.shown;
            let Some(position) = shown.iter().position(|sheet| sheet.id == id) else {
                continue;
            };
            let request = shown.remove(position).request;
            let has_field = request.alert.field.is_some();
            let answer = answer.map(|(index, field)| AlertAnswer {
                index,
                field: has_field.then_some(field),
            });
            self.answer(request.origin, &request.alert, answer);
        }
    }

    /// Where the titlebar the window draws itself ends, in the window's
    /// logical pixels: Sabine's own titlebar, and the drag regions along the
    /// top of a frameless window or its page. `None` while the desktop
    /// draws the titlebar.
    fn alert_titlebar_height(&self) -> Option<u32> {
        if self.config.chrome == SabineWindowChrome::System {
            return None;
        }
        let along_top = |regions: &[sabine_platform::WindowRegionRect]| {
            regions
                .iter()
                .filter(|region| region.y == 0)
                .map(|region| region.height.max(0) as f32)
                .fold(0.0, f32::max)
        };
        let drawn = self.titlebar_height();
        let height = drawn
            .max(along_top(&self.config.drag_regions))
            .max(drawn + along_top(&self.page_drag_regions));
        (height > 0.0).then_some(height.round() as u32)
    }
}

fn kestrel_role(role: AlertRole) -> KestrelAlertRole {
    match role {
        AlertRole::Normal => KestrelAlertRole::Normal,
        AlertRole::Default => KestrelAlertRole::Default,
        AlertRole::Cancel => KestrelAlertRole::Cancel,
        AlertRole::Destructive => KestrelAlertRole::Destructive,
    }
}
