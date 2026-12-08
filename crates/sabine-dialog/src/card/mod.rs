//! A dialog's card: its title, message, field and buttons, laid out and
//! drawn in a desktop's [`Style`](crate::Style), over a window's page or as
//! a window of its own.

mod layout;
mod paint;

pub use layout::{CardLayout, Placement};
pub use paint::paint;

use crate::look::{Font, Rgba};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    pub fn outset(self, by: f32) -> Self {
        Self {
            x: self.x - by,
            y: self.y - by,
            width: self.width + by * 2.0,
            height: self.height + by * 2.0,
        }
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }
}

/// What a dialog says and offers.
#[derive(Clone, Copy, Debug)]
pub struct Content<'a> {
    pub title: &'a str,
    pub message: &'a str,
    /// The buttons' labels, the one that cancels first and the one that
    /// confirms last.
    pub buttons: &'a [String],
    /// Each button's role, by its index.
    pub roles: &'a [Role],
    pub field: bool,
    /// The label of the switch that shows more details, and how tall the
    /// details are while they show.
    pub details: Option<(&'a str, Option<f32>)>,
}

/// What a button does, which decides how it looks and which key picks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Normal,
    /// The main answer, drawn in the accent color and picked with Enter.
    Default,
    /// The answer that changes nothing, picked with Escape.
    Cancel,
    /// An answer that loses something, drawn as a warning.
    Destructive,
}

/// A part of a card that takes clicks or keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Field,
    Button(usize),
    Details,
}

/// What the pointer and keyboard are doing to a card.
#[derive(Clone, Copy, Debug, Default)]
pub struct Interaction {
    pub hovered: Option<Part>,
    pub pressed: Option<Part>,
    pub focus: Option<Part>,
    /// Whether the keyboard moved focus, which then shows around buttons.
    pub focus_visible: bool,
}

/// Measures text the way the canvas will draw it.
pub trait Measure {
    fn width(&mut self, text: &str, font: &Font) -> f32;
    fn height(&mut self, text: &str, font: &Font, width: f32) -> f32;
}

/// Where a card draws.
pub trait Canvas {
    fn rect(&mut self, rect: Rect, radius: f32, color: Rgba);
    fn text(&mut self, rect: Rect, text: &str, font: &Font, color: Rgba, centered: bool);
    /// A straight stroke with round ends.
    fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: Rgba);
}
