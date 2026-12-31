//! Reads `deny.toml` as text for the test of `crates.md` *Tests*: licences equal L1, skips are D1 crates with
//! exact versions, and every advisory exception carries a date that is not past.

/// Days since 1970-01-01 of a `YYYY-MM-DD` date.
pub fn parse_date(s: &str) -> Option<i64> {
    let p: Vec<&str> = s.split('-').collect();
    if p.len() != 3 || p[0].len() != 4 || p[1].len() != 2 || p[2].len() != 2 {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from civil (H. Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}

pub fn today() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    (secs / 86400) as i64
}

/// The text between the brackets of `key = [ … ]` inside `[section]`.
pub fn array<'a>(toml: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let head = format!("[{section}]");
    let start = toml.lines().position(|l| l.trim() == head)?;
    let mut offset = toml
        .lines()
        .take(start + 1)
        .map(|l| l.len() + 1)
        .sum::<usize>();
    for line in toml[offset.min(toml.len())..].lines() {
        let t = line.trim();
        if t.starts_with('[') && !t.starts_with("[[") {
            return None;
        }
        if let Some(rest) = t.strip_prefix(key)
            && rest.trim_start().starts_with('=')
        {
            let open = offset + line.find('[')?;
            let mut depth = 0;
            for (i, ch) in toml[open..].char_indices() {
                match ch {
                    '[' => depth += 1,
                    ']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(&toml[open + 1..open + i]);
                        }
                    }
                    _ => {}
                }
            }
            return None;
        }
        offset += line.len() + 1;
    }
    None
}

/// The quoted strings of a text, in order.
pub fn strings(s: &str) -> Vec<String> {
    s.split('"').skip(1).step_by(2).map(String::from).collect()
}

/// The `{ … }` entries of an array.
pub fn entries(s: &str) -> Vec<&str> {
    s.split('{')
        .skip(1)
        .filter_map(|e| e.split_once('}').map(|(a, _)| a))
        .collect()
}

/// Whether an array holds a quoted value outside its `{ … }` entries.
fn loose(s: &str) -> bool {
    let mut depth = 0;
    s.chars().any(|c| {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        c == '"' && depth == 0
    })
}

/// The quoted value of `key = "…"` in one entry.
pub fn value(entry: &str, key: &str) -> Option<String> {
    entry.split(',').find_map(|part| {
        let (k, v) = part.split_once('=')?;
        (k.trim() == key)
            .then(|| strings(v).into_iter().next())
            .flatten()
    })
}

/// Every problem of `deny.toml` against L1 and D1; empty when it holds.
pub fn problems(toml: &str, l1: &[String], d1: &[String], today: i64) -> Vec<String> {
    let mut out = Vec::new();
    let mut allow = array(toml, "licenses", "allow")
        .map(strings)
        .unwrap_or_default();
    let mut want = l1.to_vec();
    allow.sort();
    want.sort();
    if allow != want {
        out.push(format!("licences: allow {allow:?}, L1 {want:?}"));
    }
    for e in entries(array(toml, "bans", "skip").unwrap_or("")) {
        let c = value(e, "crate").unwrap_or_default();
        let ok = c.split_once('@').is_some_and(|(n, v)| {
            d1.iter().any(|d| d == n)
                && v.split('.').count() == 3
                && v.split('.').all(|p| p.parse::<u64>().is_ok())
        });
        if !ok {
            out.push(format!("skip without a D1 crate and an exact version: {c}"));
        }
    }
    for (sec, key) in [("bans", "skip"), ("advisories", "ignore")] {
        if array(toml, sec, key).is_some_and(loose) {
            out.push(format!("{key}: every entry is a table with a reason"));
        }
    }
    for e in entries(array(toml, "advisories", "ignore").unwrap_or("")) {
        let reason = value(e, "reason").unwrap_or_default();
        let date = reason
            .rsplit_once("until ")
            .and_then(|(_, d)| parse_date(d.trim()));
        match date {
            Some(d) if d >= today => {}
            Some(_) => out.push(format!("advisory exception past its date: {reason}")),
            None => out.push(format!(
                "advisory exception without `; until YYYY-MM-DD`: {reason}"
            )),
        }
    }
    out
}
