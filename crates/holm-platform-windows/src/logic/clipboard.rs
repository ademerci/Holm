//! Process executable stem extraction and 1-entry PID cache (`Native.cs:144-160`).

/// Matches `System.IO.Path.GetFileNameWithoutExtension` for Windows and Unix separators.
pub fn exe_stem(full_path: &str) -> &str {
    let file = full_path.rsplit(['\\', '/']).next().unwrap_or(full_path);
    if file.is_empty() {
        return "";
    }
    match file.rfind('.') {
        Some(dot) => &file[..dot],
        None => file,
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PidNameCache {
    last_pid: u32,
    last_name: String,
}

impl PidNameCache {
    pub const fn new() -> Self {
        Self {
            last_pid: 0,
            last_name: String::new(),
        }
    }

    pub fn lookup(&self, pid: u32) -> Option<&str> {
        if pid != 0 && self.last_pid == pid {
            Some(&self.last_name)
        } else {
            None
        }
    }

    pub fn insert(&mut self, pid: u32, name: String) -> &str {
        self.last_pid = pid;
        self.last_name = name;
        &self.last_name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_stem_and_pid_cache() {
        assert_eq!(exe_stem(r"C:\Program Files\Foo\Bar.EXE"), "Bar");
        assert_eq!(exe_stem(r"C:\Apps\foo.bar.exe"), "foo.bar");
        assert_eq!(exe_stem("/usr/bin/app"), "app");
        assert_eq!(exe_stem(""), "");

        let mut cache = PidNameCache::new();
        assert_eq!(cache.lookup(0), None);
        assert_eq!(cache.lookup(123), None);
        assert_eq!(cache.insert(123, "notepad".to_string()), "notepad");
        assert_eq!(cache.lookup(123), Some("notepad"));
        assert_eq!(cache.lookup(456), None);
    }
}
