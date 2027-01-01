//! App logos for notifications (WIN-039, C.18): 128 logos kept, 256 names without a logo.

use std::collections::VecDeque;

use holm_platform::Picture;

#[derive(Debug, Default)]
pub struct Logos {
    found: VecDeque<(String, Picture)>,
    none: VecDeque<String>,
}

pub enum Cached {
    Logo(Picture),
    NoLogo,
    Ask,
}

impl Logos {
    pub fn get(&self, app: &str) -> Cached {
        if let Some((_, p)) = self.found.iter().find(|(a, _)| a == app) {
            return Cached::Logo(p.clone());
        }
        if self.none.iter().any(|a| a == app) {
            return Cached::NoLogo;
        }
        Cached::Ask
    }
    pub fn put(&mut self, app: &str, logo: Option<Picture>) {
        match logo {
            Some(p) => {
                if self.found.len() == 128 {
                    self.found.pop_front();
                }
                self.found.push_back((app.to_string(), p));
            }
            None => {
                if self.none.len() == 256 {
                    self.none.pop_front();
                }
                self.none.push_back(app.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_without_logo_is_asked_once_for_ten_notifications() {
        let mut l = Logos::default();
        let mut asked = 0;
        for _ in 0..10 {
            if let Cached::Ask = l.get("App.NoLogo") {
                asked += 1;
                l.put("App.NoLogo", None);
            }
        }
        assert_eq!(asked, 1);
    }

    #[test]
    fn bounded() {
        let mut l = Logos::default();
        for i in 0..300 {
            l.put(&format!("a{i}"), Some(Picture::default()));
            l.put(&format!("n{i}"), None);
        }
        assert!(matches!(l.get("a0"), Cached::Ask));
        assert!(matches!(l.get("a299"), Cached::Logo(_)));
        assert!(matches!(l.get("n0"), Cached::Ask));
        assert!(matches!(l.get("n299"), Cached::NoLogo));
    }
}
