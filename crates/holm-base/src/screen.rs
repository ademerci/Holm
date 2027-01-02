//! Screens and rectangles in device pixels (`overlay-window.md` *State*; `crates.md` puts them in `holm-base`).

/// A rectangle in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// A screen by the text the backend gives: device name on Windows, output name on Linux.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct ScreenId(pub String);

/// `overlay-window.md` *State*: one screen; place and size in device pixels.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Screen {
    pub id: ScreenId,
    pub name: Option<String>,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub work: Rect,
    pub scaling: f64,
    pub refresh_mhz: Option<u32>,
    pub primary: bool,
}

impl Rect {
    pub fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    /// The smallest rectangle holding both; an empty one counts as nothing.
    pub fn union(self, o: Rect) -> Rect {
        if o.is_empty() {
            return self;
        }
        if self.is_empty() {
            return o;
        }
        let (l, t) = (self.x.min(o.x), self.y.min(o.y));
        let r = (self.x + self.width).max(o.x + o.width);
        let b = (self.y + self.height).max(o.y + o.height);
        Rect {
            x: l,
            y: t,
            width: r - l,
            height: b - t,
        }
    }

    /// The part inside `o`; empty (width or height 0) when they do not meet.
    pub fn intersect(self, o: Rect) -> Rect {
        let (l, t) = (self.x.max(o.x), self.y.max(o.y));
        let r = (self.x + self.width).min(o.x + o.width);
        let b = (self.y + self.height).min(o.y + o.height);
        Rect {
            x: l,
            y: t,
            width: (r - l).max(0),
            height: (b - t).max(0),
        }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}

/// `crates.md`: the shortcut; `key` is one of A to Z, 0 to 9, F1 to F12, Space (`overlay-window.md` part 3).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HotKeyCombo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: String,
}
