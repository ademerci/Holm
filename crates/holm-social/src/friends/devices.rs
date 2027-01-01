//! V1, V3, V4 and table T5: the list of own computers.

use holm_base::text::remove_unsafe;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub last_word: i64,
}

/// At most 32 own computers, each listed 30 min after its last word.
#[derive(Debug, Default)]
pub struct Devices {
    list: Vec<Device>,
}

const MAX: usize = 32;
const LISTED: i64 = 1800;

impl Devices {
    pub fn list(&self) -> &[Device] {
        &self.list
    }

    /// V3: a `device` note from `id`. Returns the ids that went (`DeviceGone`).
    pub fn heard(&mut self, id: &str, name: &str, now: i64) -> Vec<String> {
        let name: String = remove_unsafe(name, false, false).trim().to_string();
        let name = if name.is_empty() {
            "Holm".to_string()
        } else {
            name
        };
        let mut gone = Vec::new();
        // The same name with a new id replaces the old entry.
        self.list.retain(|d| {
            let keep = d.id == id || d.name != name;
            if !keep {
                gone.push(d.id.clone());
            }
            keep
        });
        match self.list.iter_mut().find(|d| d.id == id) {
            Some(d) => {
                d.name = name;
                d.last_word = now;
            }
            None => {
                if self.list.len() >= MAX
                    && let Some(i) = (0..self.list.len()).min_by_key(|&i| self.list[i].last_word)
                {
                    gone.push(self.list.remove(i).id);
                }
                self.list.push(Device {
                    id: id.to_string(),
                    name,
                    last_word: now,
                });
            }
        }
        gone
    }

    /// `DeviceEnd`: entries 30 min after their last word go.
    pub fn expire(&mut self, now: i64) -> Vec<String> {
        let (gone, keep): (Vec<_>, Vec<_>) = self
            .list
            .drain(..)
            .partition(|d| now - d.last_word >= LISTED);
        self.list = keep;
        gone.into_iter().map(|d| d.id).collect()
    }

    /// V4: a failed send removes it until it speaks again.
    pub fn failed(&mut self, id: &str) -> bool {
        let n = self.list.len();
        self.list.retain(|d| d.id != id);
        n != self.list.len()
    }
}
