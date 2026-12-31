//! Reads the tables E1, O1, F1, D1, L1 and M1 of `docs/design/crates.md` (*How the tables are read*).

use std::collections::BTreeMap;

pub type Row = BTreeMap<String, String>;

/// The first table under the heading `### Table <id>`, as rows of column name to cell (backticks removed).
pub fn raw(md: &str, id: &str) -> Option<Vec<Row>> {
    let mut lines = md.lines().skip_while(|l| {
        let rest = l.strip_prefix("### Table ").unwrap_or("");
        !(rest == id || rest.starts_with(&format!("{id}:")) || rest.starts_with(&format!("{id} ")))
    });
    lines.next()?;
    let mut table = lines
        .skip_while(|l| !l.trim_start().starts_with('|') && !l.starts_with('#'))
        .take_while(|l| l.trim_start().starts_with('|'));
    let header = cells(table.next()?);
    let sep = table.next()?;
    if !cells(sep)
        .iter()
        .all(|c| !c.is_empty() && c.chars().all(|ch| ch == '-' || ch == ':'))
    {
        return None;
    }
    let mut rows = Vec::new();
    for line in table {
        let c = cells(line);
        if c.len() != header.len() {
            return None;
        }
        rows.push(header.iter().cloned().zip(c).collect());
    }
    Some(rows)
}

fn cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    t.split('|')
        .map(|c| c.replace('`', "").trim().to_string())
        .collect()
}

/// A list cell: `—` is the empty list, otherwise names separated by commas.
pub fn list(cell: &str) -> Option<Vec<String>> {
    if cell == "—" {
        return Some(Vec::new());
    }
    let v: Vec<String> = cell.split(',').map(|s| s.trim().to_string()).collect();
    v.iter().all(|s| !s.is_empty()).then_some(v)
}

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Own crates are written without `holm-` outside the `Crate` column; `holm` and `xtask` stay as they are.
pub fn full(short: &str) -> String {
    match short {
        "holm" | "xtask" => short.to_string(),
        s => format!("holm-{s}"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Normal,
    Build,
    Dev,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Normal => "normal",
            Kind::Build => "build",
            Kind::Dev => "development",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Linux,
}

#[derive(Debug, Clone)]
pub struct E1 {
    pub krate: String,
    pub level: Option<u32>,
    pub edges: Vec<(String, Kind)>,
}

/// One entry of `Named by`: an own crate (`None` is `*`) with the kind and section its bracket asks for.
#[derive(Debug, Clone)]
pub struct Namer {
    pub krate: Option<String>,
    pub kind: Kind,
    pub os: Option<Os>,
}

#[derive(Debug, Clone)]
pub struct O1 {
    pub krate: String,
    pub version: Option<String>,
    pub named_by: Vec<Namer>,
    pub default: bool,
    pub features: Option<Vec<String>>, // None is `any`
}

#[derive(Debug, Clone)]
pub struct F1 {
    pub crates: Vec<String>,
    pub from: Option<Vec<String>>, // None is `*`
    pub except: Vec<String>,
    pub allowed_below: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct M1 {
    pub krate: String,
    pub areas: Vec<String>,
    pub shared: Vec<String>,
    pub extra: Vec<(Option<String>, String)>, // `*>to` has None
}

#[derive(Debug, Default)]
pub struct Rules {
    pub e1: Vec<E1>,
    pub o1: Vec<O1>,
    pub f1: Vec<F1>,
    pub m1: Vec<M1>,
}

fn col<'a>(r: &'a Row, name: &str) -> Option<&'a str> {
    r.get(name).map(String::as_str)
}

pub fn e1(md: &str) -> Option<Vec<E1>> {
    let rows = raw(md, "E1")?;
    let names: Vec<String> = rows
        .iter()
        .filter_map(|r| r.get("Crate").cloned())
        .collect();
    let mut out = Vec::new();
    for r in &rows {
        let krate = col(r, "Crate")?.to_string();
        if !is_name(&krate) {
            return None;
        }
        let level = match col(r, "Level")? {
            "—" => None,
            n => Some(n.parse().ok()?),
        };
        let mut edges = Vec::new();
        for (c, k) in [("N", Kind::Normal), ("B", Kind::Build), ("D", Kind::Dev)] {
            for s in list(col(r, c)?)? {
                let f = full(&s);
                if !names.contains(&f) {
                    return None;
                }
                edges.push((f, k));
            }
        }
        out.push(E1 {
            krate,
            level,
            edges,
        });
    }
    Some(out)
}

fn version_word(s: &str) -> Option<Option<String>> {
    if s == "not read" {
        return Some(None);
    }
    let ok = !s.is_empty()
        && s.split('.')
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    ok.then(|| Some(s.to_string()))
}

fn date_word(s: &str) -> bool {
    s == "not read" || crate::deny::parse_date(s).is_some()
}

pub fn o1(md: &str, own: &[String]) -> Option<Vec<O1>> {
    let mut out = Vec::new();
    for r in raw(md, "O1")? {
        let krate = col(&r, "Outside crate")?.to_string();
        if !is_name(&krate) || !date_word(col(&r, "Seen")?) {
            return None;
        }
        let version = version_word(col(&r, "Version")?)?;
        let mut named_by = Vec::new();
        for e in list(col(&r, "Named by")?)? {
            let (name, bracket) = match e.split_once('(') {
                Some((n, b)) => (n.trim(), Some(b.strip_suffix(')')?.trim())),
                None => (e.as_str(), None),
            };
            let (kind, os) = match bracket {
                None => (Kind::Normal, None),
                Some("windows") => (Kind::Normal, Some(Os::Windows)),
                Some("linux") => (Kind::Normal, Some(Os::Linux)),
                Some("build windows") => (Kind::Build, Some(Os::Windows)),
                Some("dev") => (Kind::Dev, None),
                Some(_) => return None,
            };
            let krate = match name {
                "*" => None,
                n if own.contains(&full(n)) => Some(full(n)),
                _ => return None,
            };
            named_by.push(Namer { krate, kind, os });
        }
        let default = match col(&r, "Default")? {
            "on" => true,
            "off" => false,
            _ => return None,
        };
        let features = match col(&r, "Features")? {
            "any" => None,
            c => Some(list(c)?),
        };
        out.push(O1 {
            krate,
            version,
            named_by,
            default,
            features,
        });
    }
    Some(out)
}

fn own_list(cell: &str, own: &[String]) -> Option<Option<Vec<String>>> {
    if cell == "*" {
        return Some(None);
    }
    let v: Vec<String> = list(cell)?.iter().map(|s| full(s)).collect();
    v.iter().all(|s| own.contains(s)).then_some(Some(v))
}

pub fn f1(md: &str, own: &[String]) -> Option<Vec<F1>> {
    let mut out = Vec::new();
    for r in raw(md, "F1")? {
        let crates = list(col(&r, "Outside crates")?)?;
        let from = own_list(col(&r, "Not reachable from")?, own)?;
        let except = own_list(col(&r, "Except")?, own)??;
        let allowed_below = list(col(&r, "Allowed below")?)?
            .into_iter()
            .map(|s| if own.contains(&full(&s)) { full(&s) } else { s })
            .collect::<Vec<_>>();
        if !crates.iter().chain(&allowed_below).all(|s| is_name(s)) {
            return None;
        }
        out.push(F1 {
            crates,
            from,
            except,
            allowed_below,
        });
    }
    Some(out)
}

pub fn m1(md: &str, own: &[String]) -> Option<Vec<M1>> {
    let mut out = Vec::new();
    for r in raw(md, "M1")? {
        let krate = col(&r, "Crate")?.to_string();
        let areas = list(col(&r, "Areas")?)?;
        let shared = list(col(&r, "Shared")?)?;
        let mut extra = Vec::new();
        for e in list(col(&r, "Extra uses")?)? {
            let (from, to) = e.split_once('>')?;
            let from = (from != "*").then(|| from.to_string());
            extra.push((from, to.to_string()));
        }
        let names_ok = areas
            .iter()
            .chain(&shared)
            .all(|s| is_name(s.trim_end_matches(".rs")));
        let extra_ok = extra
            .iter()
            .all(|(f, t)| areas.contains(t) && f.as_ref().is_none_or(|f| areas.contains(f)));
        if !own.contains(&krate) || !names_ok || !extra_ok {
            return None;
        }
        out.push(M1 {
            krate,
            areas,
            shared,
            extra,
        });
    }
    Some(out)
}

pub fn d1(md: &str) -> Option<Vec<String>> {
    raw(md, "D1")?
        .iter()
        .map(|r| col(r, "Crate").filter(|c| is_name(c)).map(String::from))
        .collect()
}

pub fn l1(md: &str) -> Option<Vec<String>> {
    let rows = raw(md, "L1")?;
    let mut out = Vec::new();
    for r in &rows {
        out.extend(list(col(r, "Allowed")?)?);
    }
    Some(out)
}

/// Reads E1, O1, F1 and M1; each table that cannot be read is named in the error.
pub fn rules(md: &str) -> Result<Rules, Vec<&'static str>> {
    let e1 = e1(md);
    // The own names come from the `Crate` column alone, so a bad cell of E1 does not make the other tables unreadable.
    let own: Vec<String> = raw(md, "E1")
        .into_iter()
        .flatten()
        .filter_map(|r| r.get("Crate").cloned())
        .collect();
    let o1 = o1(md, &own);
    let f1 = f1(md, &own);
    let m1 = m1(md, &own);
    let mut bad = Vec::new();
    for (ok, id) in [
        (e1.is_some(), "E1"),
        (o1.is_some(), "O1"),
        (f1.is_some(), "F1"),
        (m1.is_some(), "M1"),
    ] {
        if !ok {
            bad.push(id);
        }
    }
    match (e1, o1, f1, m1) {
        (Some(e1), Some(o1), Some(f1), Some(m1)) => Ok(Rules { e1, o1, f1, m1 }),
        _ => Err(bad),
    }
}
