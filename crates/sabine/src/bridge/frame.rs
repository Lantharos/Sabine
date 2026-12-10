//! Bridge messages between the app, its windows and the browser host: one
//! line each, which may carry raw bytes after it.

use std::{
    io::{self, BufRead, Write},
    sync::Arc,
};

/// Starts a line whose message carries bytes: `SABINE_BRIDGE_BYTES\t<length>\t<message>`,
/// with `<length>` bytes following its newline.
pub(crate) const BYTES_PREFIX: &str = "SABINE_BRIDGE_BYTES\t";
pub(crate) const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;
/// Routes a message on the shared window-host pipe to or from one window
/// (`SABINE_WINDOW\t<window_id>\t<line>`), or every open window when `window_id` is `0`.
pub(crate) const WINDOW_FRAME_PREFIX: &str = "SABINE_WINDOW\t";
pub(crate) const ALL_WINDOWS: u32 = 0;
/// Opens a window in the shared window-host process: `SABINE_HOST_OPEN\t<window_id>\t<config_json>`.
pub(crate) const HOST_OPEN_PREFIX: &str = "SABINE_HOST_OPEN\t";
/// Immediately tears down one window in the shared window-host process:
/// `SABINE_HOST_FORCE_CLOSE\t<window_id>`.
pub(crate) const HOST_FORCE_CLOSE_PREFIX: &str = "SABINE_HOST_FORCE_CLOSE\t";
/// Closes every window and exits the shared window-host process.
pub(crate) const HOST_QUIT_LINE: &str = "SABINE_HOST_QUIT";
/// Sent by the shared window-host once one window has closed: `SABINE_WINDOW_CLOSED\t<window_id>`.
pub(crate) const WINDOW_CLOSED_PREFIX: &str = "SABINE_WINDOW_CLOSED\t";
/// Sent by the shared window-host when one window failed: `SABINE_WINDOW_FAILED\t<window_id>\t<error>`.
pub(crate) const WINDOW_FAILED_PREFIX: &str = "SABINE_WINDOW_FAILED\t";

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    pub(crate) line: String,
    pub(crate) body: Option<Vec<u8>>,
}

impl Frame {
    pub(crate) fn line(line: impl Into<String>) -> Self {
        Self {
            line: line.into(),
            body: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn encode(line: &str, body: Option<&[u8]>) -> Vec<u8> {
        with_parts(None, line, body, |parts| parts.concat())
    }

    /// Encodes a message straight into the buffer every window it goes to
    /// shares, copying its line and bytes once.
    pub(crate) fn shared(line: &str, body: Option<&[u8]>) -> Arc<[u8]> {
        with_parts(None, line, body, collect_shared)
    }

    /// Encodes a message tagged for one window (or [`ALL_WINDOWS`]) straight
    /// into a shared buffer without an intermediate line allocation.
    pub(crate) fn shared_for_window(window: u32, line: &str, body: Option<&[u8]>) -> Arc<[u8]> {
        with_parts(Some(window), line, body, collect_shared)
    }

    /// Writes a message tagged for one window directly to `output`.
    pub(crate) fn write_for_window(
        output: &mut impl Write,
        window: u32,
        line: &str,
        body: Option<&[u8]>,
    ) -> io::Result<()> {
        with_parts(Some(window), line, body, |parts| {
            for part in parts {
                if !part.is_empty() {
                    output.write_all(part)?;
                }
            }
            Ok(())
        })
    }

    /// Reads the next message from a stream, or `None` at its end.
    pub(crate) fn read(reader: &mut impl BufRead) -> io::Result<Option<Self>> {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        while line.ends_with(['\n', '\r']) {
            line.pop();
        }
        let Some((length, message)) = split_bytes_header(&line)? else {
            return Ok(Some(Self { line, body: None }));
        };
        let message = message.to_string();
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        Ok(Some(Self {
            line: message,
            body: Some(body),
        }))
    }

    /// Decodes one message whose line and bytes arrived together.
    pub(crate) fn decode(bytes: &[u8]) -> io::Result<Self> {
        let newline = bytes.iter().position(|byte| *byte == b'\n');
        let (line, rest) = match newline {
            Some(newline) => (&bytes[..newline], &bytes[newline + 1..]),
            None => (bytes, &[][..]),
        };
        let line = std::str::from_utf8(line)
            .map_err(invalid)?
            .trim_end_matches('\r');
        let Some((length, message)) = split_bytes_header(line)? else {
            return Ok(Self::line(line));
        };
        if rest.len() < length {
            return Err(invalid("a bridge message ended before its bytes"));
        }
        Ok(Self {
            line: message.to_string(),
            body: Some(rest[..length].to_vec()),
        })
    }
}

/// Splits a `SABINE_WINDOW\t<window_id>\t<line>` frame line into its window
/// id and inner line.
pub(crate) fn parse_window_frame(line: &str) -> Option<(u32, &str)> {
    let rest = line.strip_prefix(WINDOW_FRAME_PREFIX)?;
    let (id, inner) = rest.split_once('\t')?;
    Some((id.parse().ok()?, inner))
}

fn collect_shared(parts: [&[u8]; 5]) -> Arc<[u8]> {
    let mut frame = Arc::<[u8]>::new_uninit_slice(parts.iter().map(|part| part.len()).sum());
    let mut free = Arc::get_mut(&mut frame).expect("a new frame has no other owner");
    for part in parts {
        let (filled, rest) = free.split_at_mut(part.len());
        filled.write_copy_of_slice(part);
        free = rest;
    }
    unsafe { frame.assume_init() }
}

/// The pieces of a message in order: the bytes header when it carries
/// bytes, optional window tag, its line, the newline and its bytes.
fn with_parts<T>(
    window: Option<u32>,
    line: &str,
    body: Option<&[u8]>,
    encode: impl FnOnce([&[u8]; 5]) -> T,
) -> T {
    let mut header_buf = [0_u8; 48];
    let header_len = if let Some(body) = body {
        let mut cursor = io::Cursor::new(&mut header_buf[..]);
        write!(cursor, "{BYTES_PREFIX}{}\t", body.len())
            .expect("bytes header fits in stack buffer");
        cursor.position() as usize
    } else {
        0
    };
    let mut window_buf = [0_u8; 32];
    let window_len = if let Some(window) = window {
        let mut cursor = io::Cursor::new(&mut window_buf[..]);
        write!(cursor, "{WINDOW_FRAME_PREFIX}{window}\t")
            .expect("window prefix fits in stack buffer");
        cursor.position() as usize
    } else {
        0
    };
    encode([
        &header_buf[..header_len],
        &window_buf[..window_len],
        line.as_bytes(),
        b"\n",
        body.unwrap_or_default(),
    ])
}

fn split_bytes_header(line: &str) -> io::Result<Option<(usize, &str)>> {
    let Some(header) = line.strip_prefix(BYTES_PREFIX) else {
        return Ok(None);
    };
    let (length, message) = header
        .split_once('\t')
        .ok_or_else(|| invalid("a bridge message is missing its length"))?;
    let length = length.parse::<usize>().map_err(invalid)?;
    if length > MAX_BODY_BYTES {
        return Err(invalid("a bridge message carries more than 32 MiB"));
    }
    Ok(Some((length, message)))
}

fn invalid(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_bytes_follow_each_other_in_a_stream() {
        let mut stream = Vec::new();
        stream.extend(Frame::encode("SABINE_BRIDGE_EVENT\t\"a\"\tnull", None));
        stream.extend(Frame::encode(
            "SABINE_BRIDGE_EVENT\t\"b\"\tnull",
            Some(b"\n\x00\xff"),
        ));
        stream.extend(Frame::encode("SABINE_OSR_READY", None));
        let mut reader = stream.as_slice();
        let frames = std::iter::from_fn(|| Frame::read(&mut reader).unwrap()).collect::<Vec<_>>();
        assert_eq!(
            frames,
            [
                Frame::line("SABINE_BRIDGE_EVENT\t\"a\"\tnull"),
                Frame {
                    line: "SABINE_BRIDGE_EVENT\t\"b\"\tnull".to_string(),
                    body: Some(b"\n\x00\xff".to_vec()),
                },
                Frame::line("SABINE_OSR_READY"),
            ]
        );
    }

    #[test]
    fn a_message_in_one_piece_decodes_with_its_bytes() {
        let bytes = Frame::encode("SABINE_BRIDGE_REQUEST\t1\t2\t\tsave\t{}", Some(b"data"));
        let frame = Frame::decode(&bytes).unwrap();
        assert_eq!(frame.line, "SABINE_BRIDGE_REQUEST\t1\t2\t\tsave\t{}");
        assert_eq!(frame.body.as_deref(), Some(b"data".as_slice()));
    }

    #[test]
    fn shared_frames_match_encoded_ones() {
        let line = "SABINE_BRIDGE_EVENT\t\"a\"\tnull";
        assert_eq!(*Frame::shared(line, None), *Frame::encode(line, None));
        assert_eq!(
            *Frame::shared(line, Some(b"data")),
            *Frame::encode(line, Some(b"data"))
        );
    }

    #[test]
    fn truncated_bytes_are_rejected() {
        let mut bytes = Frame::encode("SABINE_BRIDGE_EVENT\t\"a\"\tnull", Some(b"data"));
        bytes.pop();
        assert!(Frame::decode(&bytes).is_err());
    }

    #[test]
    fn window_tagged_frames_round_trip_with_binary_bodies() {
        let shared = Frame::shared_for_window(7, "SABINE_BRIDGE_EVENT\t\"b\"\tnull", Some(b"xyz"));
        let mut written = Vec::new();
        Frame::write_for_window(
            &mut written,
            7,
            "SABINE_BRIDGE_EVENT\t\"b\"\tnull",
            Some(b"xyz"),
        )
        .unwrap();
        assert_eq!(&*shared, written.as_slice());
        let mut reader = written.as_slice();
        let frame = Frame::read(&mut reader).unwrap().unwrap();
        assert_eq!(
            parse_window_frame(&frame.line),
            Some((7, "SABINE_BRIDGE_EVENT\t\"b\"\tnull"))
        );
        assert_eq!(frame.body.as_deref(), Some(b"xyz".as_slice()));
    }
}
