//! Screens (WIN-010, C.3).

use holm_platform::{Rect, ScreenId};

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub id: ScreenId,
    pub name: String,
    pub rect: Rect,
    pub work: Rect,
    pub primary: bool,
    pub scale: f32,
    pub refresh_mhz: Option<u32>,
}

/// The friendly name if the display query answered, else the device name; an empty friendly name stays empty.
pub fn screen_name(device: &str, friendly: Option<&str>) -> String {
    friendly.map_or_else(|| device.to_string(), str::to_string)
}

/// `dmDisplayFrequency` in Hz to mHz; 0 or 1 is none.
pub fn refresh(hz: u32) -> Option<u32> {
    (hz > 1).then(|| hz * 1000)
}

/// The chosen screen, or the primary when the chosen one is unplugged.
pub fn chosen<'a>(list: &'a [Screen], wanted: Option<&ScreenId>) -> Option<&'a Screen> {
    wanted
        .and_then(|w| list.iter().find(|s| &s.id == w))
        .or_else(|| list.iter().find(|s| s.primary))
        .or(list.first())
}

/// An unchanged list is not sent.
#[derive(Debug, Default)]
pub struct LastScreens(Option<Vec<Screen>>);

impl LastScreens {
    pub fn changed(&mut self, list: Vec<Screen>) -> Option<Vec<Screen>> {
        (self.0.as_ref() != Some(&list)).then(|| {
            self.0 = Some(list.clone());
            list
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: &str, primary: bool, scale: f32) -> Screen {
        Screen {
            id: ScreenId(id.into()),
            name: String::new(),
            rect: Rect::default(),
            work: Rect::default(),
            primary,
            scale,
            refresh_mhz: refresh(60),
        }
    }

    #[test]
    fn unplugged_chosen_screen_gives_the_primary() {
        let list = vec![
            s("\\\\.\\DISPLAY1", false, 1.0),
            s("\\\\.\\DISPLAY2", true, 1.0),
        ];
        assert_eq!(
            chosen(&list, Some(&ScreenId("\\\\.\\DISPLAY1".into())))
                .unwrap()
                .id
                .0,
            "\\\\.\\DISPLAY1"
        );
        assert_eq!(
            chosen(&list, Some(&ScreenId("\\\\.\\DISPLAY9".into())))
                .unwrap()
                .id
                .0,
            "\\\\.\\DISPLAY2"
        );
        assert!(chosen(&[], None).is_none());
    }

    #[test]
    fn a_scaling_change_gives_a_new_list() {
        let mut last = LastScreens::default();
        assert!(last.changed(vec![s("A", true, 1.0)]).is_some());
        assert!(last.changed(vec![s("A", true, 1.0)]).is_none());
        assert!(last.changed(vec![s("A", true, 1.5)]).is_some());
    }

    #[test]
    fn names_and_refresh() {
        assert_eq!(screen_name("\\\\.\\DISPLAY1", None), "\\\\.\\DISPLAY1");
        assert_eq!(screen_name("\\\\.\\DISPLAY1", Some("")), "");
        assert_eq!(refresh(1), None);
        assert_eq!(refresh(144), Some(144_000));
    }
}
