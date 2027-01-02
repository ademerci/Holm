//! `holm-view`: the border between core and UI of `docs/design/view-models.md`:
//! picture handles, page keys, the view slot of one area (step A), and the UI's
//! drafts (steps D1 to D3).

use std::sync::Arc;

pub mod cards;
pub mod catalogue;
pub mod decor;
pub mod design;
pub mod fields;
pub mod friends;
pub mod hotkey;
pub mod hub;
pub mod motion;
pub mod placement;
pub mod rows;

#[cfg(test)]
mod cards_tests;

#[cfg(test)]
mod placement_tests;

#[cfg(test)]
mod motion_tests;

#[cfg(test)]
mod hotkey_tests;

#[cfg(test)]
mod design_tests;

#[cfg(test)]
mod tests;

pub use holm_base::FieldId;

/// A picture in a view (view rule 4): a counted reference to decoded pixels.
/// Two handles are equal when they point to the same buffer; no pixel is compared.
#[derive(Debug)]
pub struct PixelsId<P>(Arc<P>);

impl<P> PixelsId<P> {
    pub fn new(pixels: P) -> Self {
        Self(Arc::new(pixels))
    }
    pub fn pixels(&self) -> &P {
        &self.0
    }
    /// How many holders the buffer has; it is freed with the last one.
    pub fn holders(&self) -> usize {
        Arc::strong_count(&self.0)
    }
}

impl<P> Clone for PixelsId<P> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<P> PartialEq for PixelsId<P> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl<P> Eq for PixelsId<P> {}

/// The pages of the Holm window (`hub.md`, *row id* paragraph).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PageKey {
    Activity,
    Chat,
    Achievements,
    Add,
    Totp,
    Network,
    Color,
    Profile,
    Language,
    General,
    Winter,
    Popouts,
    Privacy,
    Beam,
    Friends,
    Weather,
    Start,
    Design,
    Lock,
    Updates,
}

/// What building an area's views gave in one batch (step A3).
#[derive(Debug, PartialEq)]
pub enum Built<V> {
    /// The area was not dirty, or its views equal the last ones sent.
    Unchanged,
    /// Send this whole value; `None` means the view has ended (view rule 1).
    Send(Option<V>),
    /// The builder failed: the last view stays, the caller writes `Log::Error(area, none, "view")`.
    Failed,
}

/// The last view sent and the dirty mark of one area (State table, step A).
#[derive(Debug)]
pub struct ViewSlot<V> {
    last: Option<V>,
    dirty: bool,
}

impl<V> Default for ViewSlot<V> {
    fn default() -> Self {
        Self {
            last: None,
            dirty: false,
        }
    }
}

impl<V: PartialEq + Clone> ViewSlot<V> {
    /// Step A2: view-relevant state changed in this batch.
    pub fn mark(&mut self) {
        self.dirty = true;
    }

    pub fn last(&self) -> Option<&V> {
        self.last.as_ref()
    }

    /// Step A3: build when dirty, keep only a view that differs, clear the mark.
    pub fn build<E>(&mut self, builder: impl FnOnce() -> Result<Option<V>, E>) -> Built<V> {
        if !std::mem::take(&mut self.dirty) {
            return Built::Unchanged;
        }
        match builder() {
            Ok(v) if v == self.last => Built::Unchanged,
            Ok(v) => {
                self.last = v.clone();
                Built::Send(v)
            }
            Err(_) => {
                debug_assert!(false, "view builder failed");
                Built::Failed
            }
        }
    }
}
