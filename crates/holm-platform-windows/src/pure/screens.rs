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

/// `grab_frame` (C.13): the size of a frame, longest side at most 1280, never made larger, each side at least 1.
pub fn frame_size(w: u32, h: u32) -> (u32, u32) {
    let long = w.max(h);
    if long <= 1280 {
        return (w, h);
    }
    let f = |v: u32| ((v as u64 * 1280 + long as u64 / 2) / long as u64).max(1) as u32;
    (f(w), f(h))
}

/// The pointer in a scaled frame: scaled with the frame, at least 12 px.
pub fn pointer_size(size: u32, frame_w: u32, screen_w: u32) -> u32 {
    if screen_w == 0 {
        return size.max(12);
    }
    ((size as u64 * frame_w as u64 / screen_w as u64) as u32).max(12)
}

/// A GDI grab leaves alpha 0; a picture is opaque.
pub fn opaque(bgra: &mut [u8]) {
    for px in bgra.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
}

/// The list as `ScreensChanged` carries it; an empty name is no name.
pub fn event(list: Vec<Screen>) -> holm_platform::PlatformEvent {
    holm_platform::PlatformEvent::ScreensChanged(
        list.into_iter()
            .map(|s| holm_platform::Screen {
                id: s.id,
                name: Some(s.name).filter(|n| !n.is_empty()),
                x: s.rect.x,
                y: s.rect.y,
                width: s.rect.width,
                height: s.rect.height,
                work: s.work,
                scaling: s.scale as f64,
                refresh_mhz: s.refresh_mhz,
                primary: s.primary,
            })
            .collect(),
    )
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

    #[test]
    fn frame_sizes() {
        assert_eq!(frame_size(1920, 1080), (1280, 720));
        assert_eq!(frame_size(1080, 1920), (720, 1280));
        assert_eq!(frame_size(1280, 800), (1280, 800));
        assert_eq!(frame_size(640, 480), (640, 480));
        assert_eq!(frame_size(5000, 1), (1280, 1));
        assert_eq!(pointer_size(32, 1280, 3840), 12);
        assert_eq!(pointer_size(32, 1280, 1920), 21);
        assert_eq!(pointer_size(32, 1280, 0), 32);
        let mut b = [1, 2, 3, 0, 4, 5, 6, 0];
        opaque(&mut b);
        assert_eq!(b, [1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn screens_event_keeps_place_and_drops_empty_names() {
        let r = Rect {
            x: -1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let s = |name: &str| Screen {
            id: ScreenId("\\\\.\\DISPLAY1".into()),
            name: name.into(),
            rect: r,
            work: Rect { height: 1040, ..r },
            primary: false,
            scale: 1.5,
            refresh_mhz: Some(60_000),
        };
        let holm_platform::PlatformEvent::ScreensChanged(v) = event(vec![s("Dell"), s("")]) else {
            panic!()
        };
        assert_eq!((v[0].x, v[0].width, v[0].work.height), (-1920, 1920, 1040));
        assert_eq!(v[0].name.as_deref(), Some("Dell"));
        assert_eq!(v[1].name, None);
        assert_eq!(v[0].scaling, 1.5);
    }
}
