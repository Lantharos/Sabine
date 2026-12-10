use std::{
    io::Write,
    process::ChildStdin,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
};

use crossbeam_channel::{Sender, select_biased};

/// Messages queued for one window host before a sender waits for it to catch up.
const QUEUED_MESSAGES: usize = 512;

static NEXT_WRITER_ID: AtomicU64 = AtomicU64::new(1);

/// Writes bridge messages to a window host, in order. Answers to pages' calls
/// go ahead of queued events and never wait, so the workers every window
/// shares are never held up by one that is behind.
#[derive(Clone)]
pub(crate) struct BridgeWriter {
    id: u64,
    #[cfg(target_os = "windows")]
    host_pid: u32,
    events: Sender<Arc<[u8]>>,
    answers: Sender<Arc<[u8]>>,
}

impl BridgeWriter {
    pub(crate) fn spawn(
        mut stdin: ChildStdin,
        #[cfg(target_os = "windows")] host_pid: u32,
    ) -> Self {
        let id = NEXT_WRITER_ID.fetch_add(1, Ordering::Relaxed);
        let (events, queued_events) = crossbeam_channel::bounded::<Arc<[u8]>>(QUEUED_MESSAGES);
        let (answers, queued_answers) = crossbeam_channel::unbounded::<Arc<[u8]>>();
        thread::spawn(move || {
            loop {
                let frame = select_biased! {
                    recv(queued_answers) -> frame => frame,
                    recv(queued_events) -> frame => frame,
                };
                let Ok(frame) = frame else {
                    break;
                };
                if stdin.write_all(&frame).is_err() {
                    break;
                }
            }
        });
        Self {
            id,
            #[cfg(target_os = "windows")]
            host_pid,
            events,
            answers,
        }
    }

    pub(super) fn id(&self) -> u64 {
        self.id
    }

    #[cfg(target_os = "windows")]
    pub(super) fn host_pid(&self) -> u32 {
        self.host_pid
    }

    /// Queues a message, waiting while the window host is behind. Returns
    /// false once the host has closed.
    pub(crate) fn send(&self, frame: Arc<[u8]>) -> bool {
        self.events.send(frame).is_ok()
    }

    /// Queues an answer to one of a page's calls. Returns false once the host
    /// has closed.
    pub(super) fn answer(&self, frame: Arc<[u8]>) -> bool {
        self.answers.send(frame).is_ok()
    }
}
