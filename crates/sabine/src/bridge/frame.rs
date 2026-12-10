//! Bridge messages between the app, its windows and the browser host.
//!
//! Parent ↔ window-host stdio uses a fixed 16-byte little-endian binary header
//! (`SBF1`, `window: u32`, `line_len: u32`, `body_len: u32` with `u32::MAX` for
//! no body) so neither side scans for newlines or escapes binary payloads.
//! Browser → window-host `KIND_BRIDGE_REQUEST` payloads still decode through
//! [`Frame::decode`].

use std::{
    io::{self, Read, Write},
    sync::Arc,
};

/// Starts a line whose message carries bytes from the C++ browser host:
/// `SABINE_BRIDGE_BYTES\t<length>\t<message>`, with `<length>` bytes following
/// its newline.
pub(crate) const BYTES_PREFIX: &str = "SABINE_BRIDGE_BYTES\t";
pub(crate) const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;
const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;

const FRAME_MAGIC: [u8; 4] = *b"SBF1";
const FRAME_HEADER_LEN: usize = 16;
const NO_BODY: u32 = u32::MAX;

/// Targets every open window (or host-level commands when used with `HOST_*`).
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

    /// Encodes a host-level or broadcast message (`window = 0`) straight into
    /// a shared `SBF1` binary frame buffer.
    pub(crate) fn shared(line: &str, body: Option<&[u8]>) -> Arc<[u8]> {
        Self::shared_for_window(ALL_WINDOWS, line, body)
    }

    /// Encodes a message tagged for `window` (or [`ALL_WINDOWS`]) straight
    /// into a shared `SBF1` binary frame buffer.
    pub(crate) fn shared_for_window(window: u32, line: &str, body: Option<&[u8]>) -> Arc<[u8]> {
        let header = encode_header(window, line.len(), body.map(<[u8]>::len));
        let body = body.unwrap_or_default();
        let total = header.len() + line.len() + body.len();
        let mut frame = Arc::<[u8]>::new_uninit_slice(total);
        let free = Arc::get_mut(&mut frame).expect("a new frame has no other owner");
        let (h, rest) = free.split_at_mut(header.len());
        h.write_copy_of_slice(&header);
        let (l, b) = rest.split_at_mut(line.len());
        l.write_copy_of_slice(line.as_bytes());
        b.write_copy_of_slice(body);
        unsafe { frame.assume_init() }
    }

    /// Writes an `SBF1` binary frame tagged for `window` directly to `output`.
    pub(crate) fn write_for_window(
        output: &mut impl Write,
        window: u32,
        line: &str,
        body: Option<&[u8]>,
    ) -> io::Result<()> {
        let header = encode_header(window, line.len(), body.map(<[u8]>::len));
        output.write_all(&header)?;
        if !line.is_empty() {
            output.write_all(line.as_bytes())?;
        }
        if let Some(body) = body
            && !body.is_empty()
        {
            output.write_all(body)?;
        }
        Ok(())
    }

    /// Reads the next `SBF1` binary frame from a stream, or `None` at clean EOF.
    pub(crate) fn read_pipe(reader: &mut impl Read) -> io::Result<Option<(u32, Self)>> {
        let mut header = [0_u8; FRAME_HEADER_LEN];
        let mut read = 0;
        while read < FRAME_HEADER_LEN {
            match reader.read(&mut header[read..]) {
                Ok(0) if read == 0 => return Ok(None),
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "truncated bridge frame header",
                    ));
                }
                Ok(n) => read += n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        if header[0..4] != FRAME_MAGIC {
            return Err(invalid("invalid bridge frame magic"));
        }
        let window = u32::from_le_bytes(header[4..8].try_into().unwrap());
        let line_len = u32::from_le_bytes(header[8..12].try_into().unwrap()) as usize;
        let body_len = u32::from_le_bytes(header[12..16].try_into().unwrap());
        let actual_body_len = if body_len == NO_BODY {
            0
        } else {
            let len = body_len as usize;
            if len > MAX_BODY_BYTES {
                return Err(invalid("a bridge message carries more than 32 MiB"));
            }
            len
        };
        if line_len.saturating_add(actual_body_len) > MAX_FRAME_BYTES {
            return Err(invalid("a bridge message exceeded 64 MiB"));
        }
        let mut line_bytes = vec![0_u8; line_len];
        if line_len > 0 {
            reader.read_exact(&mut line_bytes)?;
        }
        let line = String::from_utf8(line_bytes).map_err(invalid)?;
        let body = if body_len == NO_BODY {
            None
        } else {
            let mut body_bytes = vec![0_u8; actual_body_len];
            if actual_body_len > 0 {
                reader.read_exact(&mut body_bytes)?;
            }
            Some(body_bytes)
        };
        Ok(Some((window, Self { line, body })))
    }

    /// Decodes one text-framed message arriving from the C++ browser host over
    /// `KIND_BRIDGE_REQUEST`.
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

fn encode_header(window: u32, line_len: usize, body_len: Option<usize>) -> [u8; FRAME_HEADER_LEN] {
    let mut header = [0_u8; FRAME_HEADER_LEN];
    header[0..4].copy_from_slice(&FRAME_MAGIC);
    header[4..8].copy_from_slice(&window.to_le_bytes());
    header[8..12].copy_from_slice(&(line_len as u32).to_le_bytes());
    header[12..16].copy_from_slice(&body_len.map_or(NO_BODY, |len| len as u32).to_le_bytes());
    header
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
    fn lines_and_bytes_follow_each_other_in_a_binary_stream() {
        let mut stream = Vec::new();
        Frame::write_for_window(&mut stream, 1, "SABINE_BRIDGE_EVENT\t\"a\"\tnull", None).unwrap();
        Frame::write_for_window(
            &mut stream,
            2,
            "SABINE_BRIDGE_EVENT\t\"b\"\tnull",
            Some(b"\n\x00\xff"),
        )
        .unwrap();
        Frame::write_for_window(&mut stream, 0, "SABINE_OSR_READY", Some(&[])).unwrap();
        let mut reader = stream.as_slice();
        let frames =
            std::iter::from_fn(|| Frame::read_pipe(&mut reader).unwrap()).collect::<Vec<_>>();
        assert_eq!(
            frames,
            [
                (1, Frame::line("SABINE_BRIDGE_EVENT\t\"a\"\tnull")),
                (
                    2,
                    Frame {
                        line: "SABINE_BRIDGE_EVENT\t\"b\"\tnull".to_string(),
                        body: Some(b"\n\x00\xff".to_vec()),
                    }
                ),
                (
                    0,
                    Frame {
                        line: "SABINE_OSR_READY".to_string(),
                        body: Some(Vec::new()),
                    }
                ),
            ]
        );
    }

    #[test]
    fn shared_frames_match_written_ones() {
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
        let (window, frame) = Frame::read_pipe(&mut reader).unwrap().unwrap();
        assert_eq!(window, 7);
        assert_eq!(frame.line, "SABINE_BRIDGE_EVENT\t\"b\"\tnull");
        assert_eq!(frame.body.as_deref(), Some(b"xyz".as_slice()));
    }

    #[test]
    fn a_browser_message_in_one_piece_decodes_with_its_bytes() {
        let bytes = format!("{BYTES_PREFIX}4\tSABINE_BRIDGE_REQUEST\t1\t2\t\tsave\t{{}}\ndata");
        let frame = Frame::decode(bytes.as_bytes()).unwrap();
        assert_eq!(frame.line, "SABINE_BRIDGE_REQUEST\t1\t2\t\tsave\t{}");
        assert_eq!(frame.body.as_deref(), Some(b"data".as_slice()));
    }

    #[test]
    fn truncated_browser_bytes_are_rejected() {
        let bytes = format!("{BYTES_PREFIX}4\tSABINE_BRIDGE_EVENT\t\"a\"\tnull\ndat");
        assert!(Frame::decode(bytes.as_bytes()).is_err());
    }
}
