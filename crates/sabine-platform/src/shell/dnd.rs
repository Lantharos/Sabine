#[cfg(target_os = "linux")]
use std::sync::Arc;

/// A drag over a window or started from one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DragId(pub(super) i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DndAction {
    Copy,
    Move,
    Link,
}

/// The kinds of content Sabine reads from drags over its windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DragKind {
    Uris,
    Text,
    Html,
}

/// Content of a drag over a window, arriving after it was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DragData {
    Uris(Vec<String>),
    Text(String),
    Html(String),
}

/// What a window offers other applications when it drags content out.
#[derive(Clone, Default)]
pub struct OutgoingDrag {
    pub uris: Vec<String>,
    pub text: Option<String>,
    pub html: Option<String>,
    /// Further MIME types, made only when the receiver asks for them.
    #[cfg(target_os = "linux")]
    pub mime_types: Vec<(String, MimeData)>,
}

/// Makes the bytes of a MIME type when a receiver asks for them.
#[cfg(target_os = "linux")]
pub type MimeData = Arc<dyn Fn() -> Option<Vec<u8>> + Send + Sync>;

/// The picture under the pointer while a drag leaves the window, with the
/// pointer at `-offset` from its top left corner.
#[derive(Clone, Debug)]
pub struct DragIcon {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub offset_x: i32,
    pub offset_y: i32,
}
