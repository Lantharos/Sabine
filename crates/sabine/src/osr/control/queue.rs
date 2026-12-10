use std::{
    collections::VecDeque,
    io::{self, Write},
    sync::{Condvar, Mutex, MutexGuard},
};

use super::Wheel;
use crate::bridge::frame::{Frame, MAX_BODY_BYTES};

const CONTROL_MAGIC: [u8; 4] = *b"SBC1";
const CONTROL_HEADER_LEN: usize = 12;
const NO_BODY: u32 = u32::MAX;

const MAX_QUEUED_CONTROLS: usize = 256;
const MAX_QUEUED_BYTES: usize = 64 * 1024 * 1024;
const MAX_RELAYED_CONTROLS: usize = MAX_QUEUED_CONTROLS / 2;
const MAX_RELAYED_BYTES: usize = MAX_QUEUED_BYTES / 2;
/// Messages at least this long go to the browser as they are, instead of
/// being copied into the batch the writer sends.
const UNBATCHED_BYTES: usize = 64 * 1024;
const RETAINED_BATCH_BYTES: usize = UNBATCHED_BYTES * 4;

pub(super) enum Release {
    Accel(u64),
    Paint { slot: u32, generation: u32 },
}

pub(super) struct ControlQueue {
    state: Mutex<ControlQueueState>,
    ready: Condvar,
    space: Condvar,
}

struct ControlQueueState {
    messages: VecDeque<ControlMessage>,
    /// The frame slots the window let go of, which the browser takes back
    /// whatever else waits. They never count against the queue's limits.
    releases: Vec<Release>,
    closed: bool,
    bytes: usize,
    error: Option<String>,
}

enum ControlMessage {
    Motion(String),
    Wheel {
        wheel: Wheel,
        line: String,
    },
    TouchMove {
        id: i32,
        line: String,
    },
    PenMove(String),
    Ordered {
        line: String,
        coalescing_key: Option<ControlCoalescingKey>,
    },
    Relayed(Frame),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ControlCoalescingKey {
    Focus,
    Lifecycle,
    Resize,
}

/// Everything the writer sends to the browser in one go.
#[derive(Default)]
pub(super) struct Batch {
    messages: VecDeque<ControlMessage>,
    releases: Vec<Release>,
    bytes: Vec<u8>,
}

impl Batch {
    pub(super) fn write_to(&mut self, stream: &mut impl Write) -> io::Result<()> {
        self.bytes.clear();
        for release in self.releases.drain(..) {
            let mut line = [0_u8; 64];
            let len = {
                let mut cursor = io::Cursor::new(&mut line[..]);
                match release {
                    Release::Accel(token) => write!(cursor, "accel_release\t{token}"),
                    Release::Paint { slot, generation } => {
                        write!(cursor, "paint_release\t{slot}\t{generation}")
                    }
                }
                .expect("release line fits in stack buffer");
                cursor.position() as usize
            };
            write_frame(&mut self.bytes, stream, &line[..len], None)?;
        }
        for message in self.messages.drain(..) {
            let (line, body) = message.parts();
            write_frame(&mut self.bytes, stream, line, body)?;
        }
        if !self.bytes.is_empty() {
            stream.write_all(&self.bytes)?;
            self.bytes.clear();
        }
        if self.bytes.capacity() > RETAINED_BATCH_BYTES {
            self.bytes.shrink_to(UNBATCHED_BYTES);
        }
        Ok(())
    }
}

fn encode_header(line_len: usize, body_len: Option<usize>) -> [u8; CONTROL_HEADER_LEN] {
    let mut header = [0_u8; CONTROL_HEADER_LEN];
    header[0..4].copy_from_slice(&CONTROL_MAGIC);
    header[4..8].copy_from_slice(&(line_len as u32).to_le_bytes());
    header[8..12].copy_from_slice(&body_len.map_or(NO_BODY, |len| len as u32).to_le_bytes());
    header
}

fn write_frame(
    buf: &mut Vec<u8>,
    stream: &mut impl Write,
    line: &[u8],
    body: Option<&[u8]>,
) -> io::Result<()> {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let body_len = body.map(<[u8]>::len);
    let header = encode_header(line.len(), body_len);
    let frame_len = CONTROL_HEADER_LEN + line.len() + body_len.unwrap_or(0);
    if frame_len < UNBATCHED_BYTES {
        buf.extend_from_slice(&header);
        buf.extend_from_slice(line);
        if let Some(body) = body {
            buf.extend_from_slice(body);
        }
        return Ok(());
    }
    buf.extend_from_slice(&header);
    buf.extend_from_slice(line);
    stream.write_all(buf)?;
    buf.clear();
    if let Some(body) = body
        && !body.is_empty()
    {
        stream.write_all(body)?;
    }
    Ok(())
}

impl ControlQueue {
    pub(super) fn new() -> Self {
        Self {
            state: Mutex::new(ControlQueueState {
                messages: VecDeque::new(),
                releases: Vec::new(),
                closed: false,
                bytes: 0,
                error: None,
            }),
            ready: Condvar::new(),
            space: Condvar::new(),
        }
    }

    pub(super) fn push_relayed(&self, frame: Frame) -> Result<(), String> {
        let body_len = frame.body.as_ref().map_or(0, Vec::len);
        if body_len > MAX_BODY_BYTES {
            return Err("control message body exceeds 32 MiB".to_string());
        }
        let len = frame.line.len().saturating_add(body_len);
        if len > MAX_QUEUED_BYTES {
            return Err("control message exceeds 64 MiB".to_string());
        }
        let mut state = self.lock_open_state()?;
        while state.messages.len() >= MAX_RELAYED_CONTROLS
            || (state.bytes > 0 && state.bytes + len > MAX_RELAYED_BYTES)
        {
            state = self.wait_for_space(state)?;
        }
        state.bytes += len;
        state.messages.push_back(ControlMessage::Relayed(frame));
        drop(state);
        self.ready.notify_one();
        Ok(())
    }

    /// Queues a message the browser must receive, after making room by
    /// dropping input it can do without or by waiting for the writer.
    pub(super) fn push_ordered(&self, line: String) -> Result<(), String> {
        if line.len() > MAX_QUEUED_BYTES {
            return Err("control message exceeds 64 MiB".to_string());
        }
        let coalescing_key = control_coalescing_key(&line);
        let mut state = self.lock_open_state()?;
        if let Some(key) = coalescing_key
            && let Some(index) = state
                .messages
                .iter()
                .enumerate()
                .rev()
                .take_while(|(_, message)| message.is_coalescible_state())
                .find_map(|(index, message)| message.has_coalescing_key(key).then_some(index))
            && let Some(removed) = state.messages.remove(index)
        {
            state.bytes -= removed.len();
        }
        while state.messages.len() >= MAX_QUEUED_CONTROLS
            || state.bytes + line.len() > MAX_QUEUED_BYTES
        {
            match state.messages.iter().position(ControlMessage::is_lossy) {
                Some(index) => {
                    if let Some(removed) = state.messages.remove(index) {
                        state.bytes -= removed.len();
                    }
                }
                None => state = self.wait_for_space(state)?,
            }
        }
        state.bytes += line.len();
        state.messages.push_back(ControlMessage::Ordered {
            line,
            coalescing_key,
        });
        drop(state);
        self.ready.notify_one();
        Ok(())
    }

    pub(super) fn push_release(&self, release: Release) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if state.closed {
            return;
        }
        state.releases.push(release);
        drop(state);
        self.ready.notify_one();
    }

    pub(super) fn push_motion(&self, line: String) -> Result<(), String> {
        let mut state = self.lock_open_state()?;
        if matches!(state.messages.back(), Some(ControlMessage::Motion(_)))
            && let Some(removed) = state.messages.pop_back()
        {
            state.bytes -= removed.len();
        }
        self.push_lossy(state, ControlMessage::Motion(line));
        Ok(())
    }

    pub(super) fn push_wheel(&self, wheel: Wheel) -> Result<(), String> {
        let mut state = self.lock_open_state()?;
        let queue = &mut *state;
        if let Some(ControlMessage::Wheel {
            wheel: queued,
            line,
        }) = queue.messages.back_mut()
            && queued.add(wheel)
        {
            let merged = queued.line();
            queue.bytes = queue.bytes - line.len() + merged.len();
            *line = merged;
            return Ok(());
        }
        let line = wheel.line();
        self.push_lossy(state, ControlMessage::Wheel { wheel, line });
        Ok(())
    }

    pub(super) fn push_touch_move(&self, id: i32, line: String) -> Result<(), String> {
        let mut state = self.lock_open_state()?;
        let queue = &mut *state;
        let pending = queue
            .messages
            .iter_mut()
            .rev()
            .take_while(|message| matches!(message, ControlMessage::TouchMove { .. }))
            .find_map(|message| match message {
                ControlMessage::TouchMove { id: queued, line } if *queued == id => Some(line),
                _ => None,
            });
        if let Some(pending) = pending {
            let replaced = std::mem::replace(pending, line);
            queue.bytes = queue.bytes - replaced.len() + pending.len();
            return Ok(());
        }
        self.push_lossy(state, ControlMessage::TouchMove { id, line });
        Ok(())
    }

    pub(super) fn push_pen_move(&self, line: String) -> Result<(), String> {
        let state = self.lock_open_state()?;
        self.push_lossy(state, ControlMessage::PenMove(line));
        Ok(())
    }

    /// Queues input the browser can do without, giving way to whatever must
    /// reach it when the queue is full.
    fn push_lossy(&self, mut state: MutexGuard<'_, ControlQueueState>, message: ControlMessage) {
        let len = message.len();
        if (state.messages.len() >= MAX_QUEUED_CONTROLS || state.bytes + len > MAX_QUEUED_BYTES)
            && let Some(index) = state.messages.iter().position(ControlMessage::is_lossy)
            && let Some(removed) = state.messages.remove(index)
        {
            state.bytes -= removed.len();
        }
        if state.messages.len() < MAX_QUEUED_CONTROLS && state.bytes + len <= MAX_QUEUED_BYTES {
            state.bytes += len;
            state.messages.push_back(message);
        }
        drop(state);
        self.ready.notify_one();
    }

    fn lock_open_state(&self) -> Result<MutexGuard<'_, ControlQueueState>, String> {
        let state = self
            .state
            .lock()
            .map_err(|_| "control queue lock was poisoned".to_string())?;
        state.open()?;
        Ok(state)
    }

    fn wait_for_space<'a>(
        &self,
        state: MutexGuard<'a, ControlQueueState>,
    ) -> Result<MutexGuard<'a, ControlQueueState>, String> {
        let state = self
            .space
            .wait(state)
            .map_err(|_| "control queue lock was poisoned".to_string())?;
        state.open()?;
        Ok(state)
    }

    /// Waits for what the browser has yet to receive and moves all of it
    /// into `batch`. Returns false once the queue closed.
    pub(super) fn take(&self, batch: &mut Batch) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        loop {
            if state.closed {
                return false;
            }
            if !state.messages.is_empty() || !state.releases.is_empty() {
                std::mem::swap(&mut state.messages, &mut batch.messages);
                std::mem::swap(&mut state.releases, &mut batch.releases);
                state.bytes = 0;
                drop(state);
                self.space.notify_all();
                return true;
            }
            let Ok(waited) = self.ready.wait(state) else {
                return false;
            };
            state = waited;
        }
    }

    pub(super) fn close(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.closed = true;
        }
        self.ready.notify_one();
        self.space.notify_all();
    }

    pub(super) fn fail(&self, error: io::Error) {
        if let Ok(mut state) = self.state.lock() {
            state.closed = true;
            state.error = Some(error.to_string());
            state.messages.clear();
            state.releases.clear();
            state.bytes = 0;
        }
        self.ready.notify_all();
        self.space.notify_all();
    }
}

impl ControlQueueState {
    fn open(&self) -> Result<(), String> {
        if !self.closed {
            return Ok(());
        }
        Err(self
            .error
            .clone()
            .unwrap_or_else(|| "control writer is closed".to_string()))
    }
}

impl ControlMessage {
    fn len(&self) -> usize {
        let (line, body) = self.parts();
        line.len() + body.map_or(0, <[u8]>::len)
    }

    fn parts(&self) -> (&[u8], Option<&[u8]>) {
        match self {
            Self::Motion(line)
            | Self::Wheel { line, .. }
            | Self::TouchMove { line, .. }
            | Self::PenMove(line)
            | Self::Ordered { line, .. } => (line.as_bytes(), None),
            Self::Relayed(frame) => (frame.line.as_bytes(), frame.body.as_deref()),
        }
    }

    fn is_lossy(&self) -> bool {
        matches!(
            self,
            Self::Motion(_) | Self::Wheel { .. } | Self::TouchMove { .. } | Self::PenMove(_)
        )
    }

    fn is_coalescible_state(&self) -> bool {
        matches!(
            self,
            Self::Ordered {
                coalescing_key: Some(_),
                ..
            }
        )
    }

    fn has_coalescing_key(&self, key: ControlCoalescingKey) -> bool {
        matches!(
            self,
            Self::Ordered {
                coalescing_key: Some(pending),
                ..
            } if *pending == key
        )
    }
}

fn control_coalescing_key(line: &str) -> Option<ControlCoalescingKey> {
    match line.split_once('\t').map_or(line, |(command, _)| command) {
        "focus" => Some(ControlCoalescingKey::Focus),
        "lifecycle" => Some(ControlCoalescingKey::Lifecycle),
        "resize" => Some(ControlCoalescingKey::Resize),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_all(mut bytes: &[u8]) -> Vec<(String, Option<Vec<u8>>)> {
        let mut out = Vec::new();
        while !bytes.is_empty() {
            assert!(bytes.len() >= CONTROL_HEADER_LEN);
            assert_eq!(&bytes[0..4], &CONTROL_MAGIC);
            let line_len = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
            let body_len = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
            bytes = &bytes[CONTROL_HEADER_LEN..];
            let line = std::str::from_utf8(&bytes[..line_len]).unwrap().to_string();
            bytes = &bytes[line_len..];
            let body = if body_len == NO_BODY {
                None
            } else {
                let len = body_len as usize;
                let data = bytes[..len].to_vec();
                bytes = &bytes[len..];
                Some(data)
            };
            out.push((line, body));
        }
        out
    }

    #[test]
    fn batch_writes_releases_lines_and_binary_bodies_as_sbc1_frames() {
        let queue = ControlQueue::new();
        queue.push_release(Release::Accel(7));
        queue.push_release(Release::Paint {
            slot: 2,
            generation: 9,
        });
        queue.push_ordered("focus\t0\n".to_string()).unwrap();
        queue.push_ordered("focus\t1\n".to_string()).unwrap();
        queue
            .push_relayed(Frame {
                line: "SABINE_BRIDGE_EVENT\t\"empty\"\tnull".to_string(),
                body: Some(Vec::new()),
            })
            .unwrap();
        let big = vec![0xAB; UNBATCHED_BYTES + 128];
        queue
            .push_relayed(Frame {
                line: "SABINE_BRIDGE_RESPONSE\t1\t2\tok\t{}".to_string(),
                body: Some(big.clone()),
            })
            .unwrap();

        let mut batch = Batch::default();
        assert!(queue.take(&mut batch));
        let mut wire = Vec::new();
        batch.write_to(&mut wire).unwrap();

        assert_eq!(
            decode_all(&wire),
            vec![
                ("accel_release\t7".to_string(), None),
                ("paint_release\t2\t9".to_string(), None),
                ("focus\t1".to_string(), None),
                (
                    "SABINE_BRIDGE_EVENT\t\"empty\"\tnull".to_string(),
                    Some(Vec::new())
                ),
                (
                    "SABINE_BRIDGE_RESPONSE\t1\t2\tok\t{}".to_string(),
                    Some(big)
                ),
            ]
        );
    }
}
