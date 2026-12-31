//! Table M1 of `docs/design/crates.md`: which area folder of a crate may use which (rule 5, a text check).

use crate::edges::Finding;
use crate::tables::M1;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// Removes comments and the contents of string and character literals; lifetimes stay.
pub fn strip(src: &str) -> String {
    let c: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let ident = |ch: char| ch.is_alphanumeric() || ch == '_';
    while i < c.len() {
        if c[i] == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if c[i] == '/' && c.get(i + 1) == Some(&'*') {
            let mut depth = 0;
            while i < c.len() {
                if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            out.push(' ');
        } else if c[i] == 'r'
            && (i == 0 || !ident(c[i - 1]) || (c[i - 1] == 'b' && (i < 2 || !ident(c[i - 2]))))
            && matches!(c.get(i + 1), Some('"') | Some('#'))
        {
            let mut j = i + 1;
            let mut hashes = 0;
            while c.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if c.get(j) != Some(&'"') {
                out.push(c[i]);
                i += 1;
                continue;
            }
            j += 1;
            while j < c.len() && !(c[j] == '"' && (1..=hashes).all(|k| c.get(j + k) == Some(&'#')))
            {
                j += 1;
            }
            i = j + 1 + hashes;
            out.push_str("\"\"");
        } else if c[i] == '"' {
            i += 1;
            while i < c.len() && c[i] != '"' {
                i += if c[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
            out.push_str("\"\"");
        } else if c[i] == '\'' {
            if c.get(i + 1) == Some(&'\\') {
                i += 2;
                while i < c.len() && c[i] != '\'' {
                    i += 1;
                }
                i += 1;
                out.push_str("' '");
            } else if c.get(i + 2) == Some(&'\'') {
                i += 3;
                out.push_str("' '");
            } else {
                out.push('\'');
                i += 1;
            }
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

fn is_ident(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Every word at `i` that stands alone (not part of a longer name, not `$crate`).
fn word_at(t: &[char], i: usize, w: &str) -> bool {
    let wc: Vec<char> = w.chars().collect();
    t.len() >= i + wc.len()
        && t[i..i + wc.len()] == wc[..]
        && (i == 0 || !(is_ident(t[i - 1]) || t[i - 1] == '$'))
        && t.get(i + wc.len()).is_none_or(|c| !is_ident(*c))
}

/// The index after the last non-space character before `i`.
fn back_ws(t: &[char], mut i: usize) -> usize {
    while i > 0 && t[i - 1].is_whitespace() {
        i -= 1;
    }
    i
}

/// Whether the text before `i` (spaces skipped) ends with the word `w`.
fn ends_with_word(t: &[char], i: usize, w: &str) -> bool {
    let k = back_ws(t, i);
    let n = w.chars().count();
    k >= n && word_at(t, k - n, w)
}

fn skip_ws(t: &[char], mut i: usize) -> usize {
    while i < t.len() && t[i].is_whitespace() {
        i += 1;
    }
    i
}

fn sep_at(t: &[char], i: usize) -> Option<usize> {
    let i = skip_ws(t, i);
    (t.get(i) == Some(&':') && t.get(i + 1) == Some(&':')).then(|| skip_ws(t, i + 2))
}

fn ident_at(t: &[char], i: usize) -> String {
    t[i..].iter().take_while(|c| is_ident(**c)).collect()
}

/// The names at the crate root that a path tail at `i` reaches; `Err` for a way to the root itself.
fn tail(t: &[char], i: usize, names: &mut Vec<String>, escapes: &mut Vec<String>) {
    if t.get(i) == Some(&'{') {
        let (mut depth, mut j, mut start) = (0, i, i + 1);
        while j < t.len() {
            match t[j] {
                '{' => depth += 1,
                '}' | ',' if depth == 1 => {
                    let item: String = t[start..j].iter().collect();
                    let item = item.trim();
                    let first: String = item.chars().take_while(|c| is_ident(*c)).collect();
                    if first == "self" || item == "*" {
                        escapes.push(format!("crate root through `{item}` in a group"));
                    } else if !first.is_empty() {
                        names.push(first);
                    }
                    start = j + 1;
                    if t[j] == '}' {
                        break;
                    }
                }
                '}' => depth -= 1,
                _ => {}
            }
            j += 1;
        }
    } else if t.get(i) == Some(&'*') {
        escapes.push("crate root through `*`".into());
    } else {
        let n = ident_at(t, i);
        if !n.is_empty() {
            names.push(n);
        }
    }
}

/// Root names a file uses. `depth` is the depth of the file's module below its area (rule 5).
pub fn uses(src: &str, depth: usize) -> (Vec<String>, Vec<String>) {
    let t: Vec<char> = strip(src).chars().collect();
    let (mut names, mut escapes) = (Vec::new(), Vec::new());
    // Inline `mod x {` blocks add one level each.
    let mut stack: Vec<bool> = Vec::new();
    let mut inline = 0usize;
    let mut i = 0;
    while i < t.len() {
        match t[i] {
            '{' => {
                let mut j = back_ws(&t, i);
                let end = j;
                while j > 0 && is_ident(t[j - 1]) {
                    j -= 1;
                }
                let k = back_ws(&t, j);
                let is_mod = j < end
                    && k >= 3
                    && t[k - 3..k] == ['m', 'o', 'd']
                    && (k == 3 || !is_ident(t[k - 4]));
                stack.push(is_mod);
                inline += is_mod as usize;
            }
            '}' if stack.pop() == Some(true) => inline -= 1,
            _ => {}
        }
        if word_at(&t, i, "crate") {
            let after = i + 5;
            if let Some(j) = sep_at(&t, after) {
                tail(&t, j, &mut names, &mut escapes);
            } else if word_at(&t, skip_ws(&t, after), "as") {
                escapes.push("`crate as`".into());
            } else if ends_with_word(&t, i, "extern") {
                // `extern crate x` of an outside crate is fine; only `extern crate self` reaches the root
                if word_at(&t, skip_ws(&t, after), "self") {
                    escapes.push("`extern crate self`".into());
                }
            }
        }
        if word_at(&t, i, "super") {
            let p = back_ws(&t, i);
            let continues =
                p >= 2 && t[p - 2] == ':' && t[p - 1] == ':' && ends_with_word(&t, p - 2, "super");
            if !continues {
                let (mut n, mut j) = (0, i);
                while word_at(&t, j, "super") {
                    n += 1;
                    match sep_at(&t, j + 5) {
                        Some(k) => j = k,
                        None => {
                            j = t.len();
                            break;
                        }
                    }
                }
                if n > depth + inline && j < t.len() {
                    tail(&t, j, &mut names, &mut escapes);
                }
            }
        }
        i += 1;
    }
    (names, escapes)
}

fn rs_files(dir: &Path, rel: &mut Vec<String>, out: &mut Vec<(std::path::PathBuf, usize)>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            rel.push(name);
            rs_files(&p, rel, out);
            rel.pop();
        } else if let Some(stem) = name.strip_suffix(".rs") {
            out.push((p.clone(), rel.len() + usize::from(stem != "mod")));
        }
    }
}

/// Rule 5 for one crate whose source folder is `src`.
pub fn check(src: &Path, row: &M1) -> Vec<Finding> {
    let k = row.krate.as_str();
    let mut out = Vec::new();
    let shared: Vec<String> = row
        .shared
        .iter()
        .map(|s| s.trim_end_matches(".rs").to_string())
        .collect();
    let mut units: BTreeMap<String, Vec<(std::path::PathBuf, usize)>> = BTreeMap::new();
    let Ok(rd) = fs::read_dir(src) else {
        return out;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().to_string();
        let p = e.path();
        if p.is_dir() {
            if !row.areas.contains(&name) && !shared.contains(&name) {
                out.push(Finding::new(k, "unknown folder", format!("src/{name}")));
                continue;
            }
            let mut files = Vec::new();
            rs_files(&p, &mut Vec::new(), &mut files);
            units.insert(name, files);
        } else if let Some(stem) = name.strip_suffix(".rs") {
            if row.areas.iter().any(|a| a == stem) {
                out.push(Finding::new(
                    k,
                    "unknown folder",
                    format!("src/{name} (an area is a folder)"),
                ));
            } else if shared.iter().any(|s| s == stem) {
                units.insert(stem.to_string(), vec![(p, 0)]);
            }
        }
    }
    let mut graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (from, to) in &row.extra {
        for a in row
            .areas
            .iter()
            .filter(|a| from.as_ref().is_none_or(|f| f == *a) && *a != to)
        {
            graph.entry(a.clone()).or_default().insert(to.clone());
        }
    }
    for (unit, files) in &units {
        let is_area = row.areas.contains(unit);
        let mut used = BTreeSet::new();
        for (path, depth) in files {
            let Ok(text) = fs::read_to_string(path) else {
                continue;
            };
            let (names, escapes) = uses(&text, *depth);
            for e in escapes {
                out.push(Finding::new(
                    k,
                    "area uses area",
                    format!("{unit} -> crate root ({e})"),
                ));
            }
            used.extend(names);
        }
        for n in used.into_iter().filter(|n| n != unit) {
            let extra = row
                .extra
                .iter()
                .any(|(f, t)| t == &n && f.as_ref().is_none_or(|f| f == unit));
            let ok = if is_area {
                shared.contains(&n) || extra
            } else {
                shared.contains(&n)
            };
            if !ok {
                out.push(Finding::new(k, "area uses area", format!("{unit} -> {n}")));
            } else if !is_area {
                graph.entry(unit.clone()).or_default().insert(n);
            }
        }
    }
    if let Some(c) = circle(&graph) {
        out.push(Finding::new(k, "module circle", c.join(" -> ")));
    }
    out
}

fn circle(g: &BTreeMap<String, BTreeSet<String>>) -> Option<Vec<String>> {
    fn visit(
        n: &str,
        g: &BTreeMap<String, BTreeSet<String>>,
        path: &mut Vec<String>,
        done: &mut BTreeSet<String>,
    ) -> Option<Vec<String>> {
        if let Some(p) = path.iter().position(|x| x == n) {
            let mut c = path[p..].to_vec();
            c.push(n.to_string());
            return Some(c);
        }
        if done.contains(n) {
            return None;
        }
        path.push(n.to_string());
        for m in g.get(n).into_iter().flatten() {
            if let Some(c) = visit(m, g, path, done) {
                return Some(c);
            }
        }
        path.pop();
        done.insert(n.to_string());
        None
    }
    let mut done = BTreeSet::new();
    g.keys()
        .find_map(|n| visit(n, g, &mut Vec::new(), &mut done))
}
