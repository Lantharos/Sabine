use std::io;

use super::types::{Damage, DmabufFormat, ScrollDelta, SurfaceEvent};

/// A plane of a dma-buf whose descriptor travels next to the message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Plane {
    pub(crate) offset: u32,
    pub(crate) stride: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sync {
    pub(crate) acquire: (u32, u64),
    pub(crate) release: (u32, u64),
}

/// What an app asks of the window that shows its surface. Descriptors follow
/// each import: one per dma-buf plane, one for shared memory and timelines.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Request {
    Dmabuf {
        buffer: u32,
        width: u32,
        height: u32,
        format: u32,
        modifier: u64,
        y_inverted: bool,
        planes: Vec<Plane>,
    },
    Shm {
        buffer: u32,
        offset: u32,
        width: u32,
        height: u32,
        stride: u32,
        format: u32,
    },
    Timeline(u32),
    Forget(u32),
    ForgetTimeline(u32),
    Present {
        buffer: u32,
        damage: Vec<Damage>,
        sync: Option<Sync>,
    },
    Blur,
    UnlockPointer,
}

struct Writer(Vec<u8>);

impl Writer {
    fn new(tag: u8) -> Self {
        Self(vec![tag])
    }

    fn u32(mut self, value: u32) -> Self {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }

    fn i32(mut self, value: i32) -> Self {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }

    fn u64(mut self, value: u64) -> Self {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }

    fn f64(self, value: f64) -> Self {
        self.u64(value.to_bits())
    }

    fn bool(mut self, value: bool) -> Self {
        self.0.push(u8::from(value));
        self
    }

    fn bytes(self, value: &[u8]) -> Self {
        let mut writer = self.u32(value.len() as u32);
        writer.0.extend_from_slice(value);
        writer
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>().ok_or_else(truncated)?;
        self.0 = rest;
        Ok(*head)
    }

    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take::<1>()?[0])
    }

    fn u32(&mut self) -> io::Result<u32> {
        self.take().map(u32::from_le_bytes)
    }

    fn i32(&mut self) -> io::Result<i32> {
        self.take().map(i32::from_le_bytes)
    }

    fn u64(&mut self) -> io::Result<u64> {
        self.take().map(u64::from_le_bytes)
    }

    fn f64(&mut self) -> io::Result<f64> {
        self.u64().map(f64::from_bits)
    }

    fn bool(&mut self) -> io::Result<bool> {
        self.u8().map(|value| value != 0)
    }

    fn count(&mut self) -> io::Result<usize> {
        let count = self.u32()? as usize;
        (count <= self.0.len())
            .then_some(count)
            .ok_or_else(truncated)
    }

    fn string(&mut self) -> io::Result<String> {
        let len = self.count()?;
        let (text, rest) = self.0.split_at(len);
        self.0 = rest;
        String::from_utf8(text.to_vec()).map_err(|_| invalid())
    }
}

fn truncated() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "truncated surface message")
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid surface message")
}

impl Request {
    pub(crate) fn encode(&self) -> Vec<u8> {
        match self {
            Self::Dmabuf {
                buffer,
                width,
                height,
                format,
                modifier,
                y_inverted,
                planes,
            } => planes.iter().fold(
                Writer::new(0)
                    .u32(*buffer)
                    .u32(*width)
                    .u32(*height)
                    .u32(*format)
                    .u64(*modifier)
                    .bool(*y_inverted)
                    .u32(planes.len() as u32),
                |writer, plane| writer.u32(plane.offset).u32(plane.stride),
            ),
            Self::Shm {
                buffer,
                offset,
                width,
                height,
                stride,
                format,
            } => Writer::new(1)
                .u32(*buffer)
                .u32(*offset)
                .u32(*width)
                .u32(*height)
                .u32(*stride)
                .u32(*format),
            Self::Timeline(timeline) => Writer::new(2).u32(*timeline),
            Self::Forget(buffer) => Writer::new(3).u32(*buffer),
            Self::ForgetTimeline(timeline) => Writer::new(4).u32(*timeline),
            Self::Present {
                buffer,
                damage,
                sync,
            } => {
                let writer = damage.iter().fold(
                    Writer::new(5).u32(*buffer).u32(damage.len() as u32),
                    |writer, rect| {
                        writer
                            .i32(rect.x)
                            .i32(rect.y)
                            .i32(rect.width)
                            .i32(rect.height)
                    },
                );
                match sync {
                    Some(sync) => writer
                        .bool(true)
                        .u32(sync.acquire.0)
                        .u64(sync.acquire.1)
                        .u32(sync.release.0)
                        .u64(sync.release.1),
                    None => writer.bool(false),
                }
            }
            Self::Blur => Writer::new(6),
            Self::UnlockPointer => Writer::new(7),
        }
        .0
    }

    pub(crate) fn decode(bytes: &[u8]) -> io::Result<Self> {
        let mut reader = Reader(bytes);
        Ok(match reader.u8()? {
            0 => {
                let (buffer, width, height, format) =
                    (reader.u32()?, reader.u32()?, reader.u32()?, reader.u32()?);
                let modifier = reader.u64()?;
                let y_inverted = reader.bool()?;
                let count = reader.count()?;
                let planes = (0..count)
                    .map(|_| {
                        Ok(Plane {
                            offset: reader.u32()?,
                            stride: reader.u32()?,
                        })
                    })
                    .collect::<io::Result<_>>()?;
                Self::Dmabuf {
                    buffer,
                    width,
                    height,
                    format,
                    modifier,
                    y_inverted,
                    planes,
                }
            }
            1 => Self::Shm {
                buffer: reader.u32()?,
                offset: reader.u32()?,
                width: reader.u32()?,
                height: reader.u32()?,
                stride: reader.u32()?,
                format: reader.u32()?,
            },
            2 => Self::Timeline(reader.u32()?),
            3 => Self::Forget(reader.u32()?),
            4 => Self::ForgetTimeline(reader.u32()?),
            5 => {
                let buffer = reader.u32()?;
                let count = reader.count()?;
                let damage = (0..count)
                    .map(|_| {
                        Ok(Damage {
                            x: reader.i32()?,
                            y: reader.i32()?,
                            width: reader.i32()?,
                            height: reader.i32()?,
                        })
                    })
                    .collect::<io::Result<_>>()?;
                let sync = if reader.bool()? {
                    Some(Sync {
                        acquire: (reader.u32()?, reader.u64()?),
                        release: (reader.u32()?, reader.u64()?),
                    })
                } else {
                    None
                };
                Self::Present {
                    buffer,
                    damage,
                    sync,
                }
            }
            6 => Self::Blur,
            7 => Self::UnlockPointer,
            _ => return Err(invalid()),
        })
    }
}

impl SurfaceEvent {
    pub(crate) fn encode(&self) -> Vec<u8> {
        match self {
            Self::Ready {
                formats,
                explicit_sync,
            } => formats.iter().fold(
                Writer::new(0)
                    .bool(*explicit_sync)
                    .u32(formats.len() as u32),
                |writer, format| writer.u32(format.format).u64(format.modifier),
            ),
            Self::Resized {
                width,
                height,
                scale,
            } => Writer::new(1).u32(*width).u32(*height).f64(*scale),
            Self::Visible(visible) => Writer::new(2).bool(*visible),
            Self::Frame { time } => Writer::new(3).u32(*time),
            Self::Released(buffer) => Writer::new(4).u32(*buffer),
            Self::Failed { id, message } => Writer::new(5).u32(*id).bytes(message.as_bytes()),
            Self::Focus(focused) => Writer::new(6).bool(*focused),
            Self::PointerLock(locked) => Writer::new(7).bool(*locked),
            Self::Key { code, pressed } => Writer::new(8).u32(*code).bool(*pressed),
            Self::PointerMotion { x, y } => Writer::new(9).f64(*x).f64(*y),
            Self::PointerRelative { dx, dy } => Writer::new(10).f64(*dx).f64(*dy),
            Self::PointerButton { code, pressed } => Writer::new(11).u32(*code).bool(*pressed),
            Self::Scroll(ScrollDelta::Lines { x, y }) => Writer::new(12).f64(*x).f64(*y),
            Self::Scroll(ScrollDelta::Pixels { x, y }) => Writer::new(13).f64(*x).f64(*y),
            Self::PointerLeft => Writer::new(14),
            Self::Closed => Writer::new(15),
        }
        .0
    }

    pub(crate) fn decode(bytes: &[u8]) -> io::Result<Self> {
        let mut reader = Reader(bytes);
        Ok(match reader.u8()? {
            0 => {
                let explicit_sync = reader.bool()?;
                let count = reader.count()?;
                let formats = (0..count)
                    .map(|_| {
                        Ok(DmabufFormat {
                            format: reader.u32()?,
                            modifier: reader.u64()?,
                        })
                    })
                    .collect::<io::Result<_>>()?;
                Self::Ready {
                    formats,
                    explicit_sync,
                }
            }
            1 => Self::Resized {
                width: reader.u32()?,
                height: reader.u32()?,
                scale: reader.f64()?,
            },
            2 => Self::Visible(reader.bool()?),
            3 => Self::Frame {
                time: reader.u32()?,
            },
            4 => Self::Released(reader.u32()?),
            5 => Self::Failed {
                id: reader.u32()?,
                message: reader.string()?,
            },
            6 => Self::Focus(reader.bool()?),
            7 => Self::PointerLock(reader.bool()?),
            8 => Self::Key {
                code: reader.u32()?,
                pressed: reader.bool()?,
            },
            9 => Self::PointerMotion {
                x: reader.f64()?,
                y: reader.f64()?,
            },
            10 => Self::PointerRelative {
                dx: reader.f64()?,
                dy: reader.f64()?,
            },
            11 => Self::PointerButton {
                code: reader.u32()?,
                pressed: reader.bool()?,
            },
            12 => Self::Scroll(ScrollDelta::Lines {
                x: reader.f64()?,
                y: reader.f64()?,
            }),
            13 => Self::Scroll(ScrollDelta::Pixels {
                x: reader.f64()?,
                y: reader.f64()?,
            }),
            14 => Self::PointerLeft,
            15 => Self::Closed,
            _ => return Err(invalid()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_survive_the_trip() {
        let requests = [
            Request::Dmabuf {
                buffer: 3,
                width: 1920,
                height: 1080,
                format: u32::from_le_bytes(*b"XR24"),
                modifier: 0x0100_0000_0000_0001,
                y_inverted: true,
                planes: vec![Plane {
                    offset: 0,
                    stride: 7680,
                }],
            },
            Request::Present {
                buffer: 3,
                damage: vec![Damage {
                    x: 10,
                    y: 20,
                    width: 30,
                    height: 40,
                }],
                sync: Some(Sync {
                    acquire: (1, 9),
                    release: (1, 10),
                }),
            },
        ];
        for request in requests {
            assert_eq!(Request::decode(&request.encode()).unwrap(), request);
        }
    }

    #[test]
    fn events_survive_the_trip() {
        let events = [
            SurfaceEvent::Ready {
                formats: vec![DmabufFormat {
                    format: 1,
                    modifier: 2,
                }],
                explicit_sync: true,
            },
            SurfaceEvent::Failed {
                id: 4,
                message: "no".into(),
            },
            SurfaceEvent::Scroll(ScrollDelta::Pixels { x: 1.5, y: -2.0 }),
        ];
        for event in events {
            assert_eq!(SurfaceEvent::decode(&event.encode()).unwrap(), event);
        }
    }

    #[test]
    fn rejects_a_cut_off_message() {
        let bytes = Request::Forget(7).encode();
        assert!(Request::decode(&bytes[..3]).is_err());
    }
}
