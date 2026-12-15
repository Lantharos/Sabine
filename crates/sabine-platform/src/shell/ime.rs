use dpi::{LogicalPosition, LogicalSize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImePurpose {
    Normal,
    Phone,
    Url,
    Email,
    Number,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImeHint {
    pub completion: bool,
    pub spellcheck: bool,
}

/// The text around the caret, with `cursor` and `anchor` as byte offsets
/// into `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImeSurrounding {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
}

/// What the input method needs to know about the field it types into.
#[derive(Clone, Debug, PartialEq)]
pub struct ImeState {
    pub purpose: ImePurpose,
    pub hint: ImeHint,
    pub cursor_position: LogicalPosition<f64>,
    pub cursor_size: LogicalSize<f64>,
    pub surrounding: Option<ImeSurrounding>,
}
