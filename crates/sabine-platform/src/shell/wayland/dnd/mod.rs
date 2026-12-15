mod incoming;
mod outgoing;

use std::collections::HashMap;

use wayland_client::backend::ObjectId;
use wayland_client::protocol::wl_data_device_manager::DndAction as WlDndAction;

use crate::shell::{DndAction, DragId, WindowId};

/// The drags over Sabine's windows, one per seat, and the one leaving them.
#[derive(Default)]
pub(super) struct Dnd {
    incoming: HashMap<ObjectId, incoming::Session>,
    outgoing: Option<outgoing::Outgoing>,
    last_id: i64,
}

impl Dnd {
    fn next_id(&mut self) -> DragId {
        self.last_id += 1;
        DragId(self.last_id)
    }

    pub fn forget_window(&mut self, id: WindowId) {
        let devices = self
            .incoming
            .iter()
            .filter(|(_, session)| session.window == id)
            .map(|(device, _)| device.clone())
            .collect::<Vec<_>>();
        for device in devices {
            if let Some(session) = self.incoming.remove(&device) {
                session.abort();
            }
        }
    }
}

const URI_LIST: &str = "text/uri-list";
const PLAIN_TEXT: [&str; 3] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];
const HTML: [&str; 2] = ["text/html", "text/html;charset=utf-8"];

fn wl_action(action: DndAction) -> WlDndAction {
    match action {
        DndAction::Copy => WlDndAction::Copy,
        DndAction::Move => WlDndAction::Move,
        DndAction::Link => WlDndAction::empty(),
    }
}

fn action(action: WlDndAction) -> Option<DndAction> {
    if action.contains(WlDndAction::Move) {
        Some(DndAction::Move)
    } else if action.contains(WlDndAction::Copy) {
        Some(DndAction::Copy)
    } else {
        None
    }
}
