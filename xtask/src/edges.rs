//! `xtask edges`: tables E1, O1 and F1 of `docs/design/crates.md` against `cargo metadata` of one target.

use crate::tables::{Kind, Os, Rules};
use cargo_metadata::{DependencyKind, Metadata};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Finding {
    pub krate: String, // empty for the findings that belong to no crate
    pub kind: &'static str,
    pub text: String,
}

impl Finding {
    pub fn new(krate: &str, kind: &'static str, text: impl Into<String>) -> Self {
        Finding {
            krate: krate.to_string(),
            kind,
            text: text.into(),
        }
    }
    pub fn line(&self) -> String {
        if self.krate.is_empty() {
            format!("{}: {}", self.kind, self.text)
        } else {
            format!("{}: {}: {}", self.krate, self.kind, self.text)
        }
    }
}

pub struct Dep {
    pub name: String,
    pub kind: Kind,
    pub target: Option<String>,
    pub req: String,
    pub default: bool,
    pub features: BTreeSet<String>,
}

pub struct Member {
    pub name: String,
    pub dir: PathBuf,
    pub deps: Vec<Dep>,
}

/// One target's view: the workspace members and the resolved tree (normal and build edges only).
pub struct Model {
    pub members: Vec<Member>,
    nodes: HashMap<String, (String, String)>, // id -> (name, version)
    edges: HashMap<String, Vec<String>>,
    member_ids: HashMap<String, String>,
}

fn kind(k: &DependencyKind) -> Kind {
    match k {
        DependencyKind::Build => Kind::Build,
        DependencyKind::Development => Kind::Dev,
        _ => Kind::Normal,
    }
}

impl Model {
    pub fn from_metadata(m: &Metadata) -> Option<Model> {
        let mut members = Vec::new();
        let mut member_ids = HashMap::new();
        for p in m.workspace_packages() {
            member_ids.insert(p.name.to_string(), p.id.repr.clone());
            let deps = p
                .dependencies
                .iter()
                .map(|d| Dep {
                    name: d.name.clone(),
                    kind: kind(&d.kind),
                    target: d.target.as_ref().map(|t| t.to_string()),
                    req: d.req.to_string(),
                    default: d.uses_default_features,
                    features: d.features.iter().cloned().collect(),
                })
                .collect();
            let dir = p.manifest_path.parent()?.as_std_path().to_path_buf();
            members.push(Member {
                name: p.name.to_string(),
                dir,
                deps,
            });
        }
        let nodes = m
            .packages
            .iter()
            .map(|p| {
                (
                    p.id.repr.clone(),
                    (p.name.to_string(), p.version.to_string()),
                )
            })
            .collect();
        let by_id: HashMap<_, _> = m.packages.iter().map(|p| (&p.id, p)).collect();
        let mut edges = HashMap::new();
        for n in &m.resolve.as_ref()?.nodes {
            let pkg = by_id.get(&n.id)?;
            let on: Vec<String> = n.features.iter().map(|f| f.to_string()).collect();
            let next = n
                .deps
                .iter()
                .filter(|d| {
                    d.dep_kinds.is_empty()
                        || d.dep_kinds
                            .iter()
                            .any(|k| k.kind != DependencyKind::Development)
                })
                // cargo metadata keeps an optional dependency named only by a weak `x?/f` feature; cargo never builds it
                .filter(|d| {
                    let target = by_id.get(&d.pkg).map(|p| p.name.to_string());
                    pkg.dependencies
                        .iter()
                        .filter(|dep| Some(&dep.name) == target.as_ref())
                        .any(|dep| {
                            let key = dep.rename.as_deref().unwrap_or(&dep.name);
                            !dep.optional || optional_on(&pkg.features, &on, key)
                        })
                })
                .map(|d| d.pkg.repr.clone())
                .collect();
            edges.insert(n.id.repr.clone(), next);
        }
        Some(Model {
            members,
            nodes,
            edges,
            member_ids,
        })
    }
}

/// Whether the enabled `features` of a package switch on its optional dependency `dep`
/// (`dep:x`, `x/f`, or the implicit feature `x`; a weak `x?/f` does not).
pub fn optional_on(
    table: &std::collections::BTreeMap<String, Vec<String>>,
    enabled: &[String],
    dep: &str,
) -> bool {
    let explicit = table.values().flatten().any(|v| v == &format!("dep:{dep}"));
    enabled.iter().any(|f| {
        (f == dep && !explicit)
            || table.get(f).is_some_and(|vals| {
                vals.iter()
                    .any(|v| v == &format!("dep:{dep}") || v.starts_with(&format!("{dep}/")))
            })
    })
}

/// `Some(Some(os))` for a known section, `Some(None)` for none, `None` for any other text.
fn section(target: &Option<String>) -> Option<Option<Os>> {
    match target.as_deref() {
        None => Some(None),
        Some("cfg(windows)") => Some(Some(Os::Windows)),
        Some("cfg(target_os = \"linux\")") => Some(Some(Os::Linux)),
        Some(_) => None,
    }
}

fn os_word(os: Option<Os>) -> &'static str {
    match os {
        None => "no target section",
        Some(Os::Windows) => "cfg(windows)",
        Some(Os::Linux) => "cfg(target_os = \"linux\")",
    }
}

/// E1 rule 3: the program names each backend only under its system's section.
fn backend(member: &str, dep: &str) -> Option<Os> {
    match (member, dep) {
        ("holm", "holm-platform-windows") => Some(Os::Windows),
        ("holm", "holm-platform-linux") => Some(Os::Linux),
        _ => None,
    }
}

/// Steps 3 to 5 of *How the check runs* for one target.
pub fn check(model: &Model, rules: &Rules, os: Os) -> Vec<Finding> {
    let mut out = Vec::new();
    let own: Vec<&str> = rules.e1.iter().map(|r| r.krate.as_str()).collect();
    let is_own = |n: &str| own.contains(&n) || model.member_ids.contains_key(n);

    for r in &rules.e1 {
        if !model.member_ids.contains_key(&r.krate) {
            out.push(Finding::new(
                &r.krate,
                "missing crate",
                "a row of E1 without a workspace member",
            ));
        }
    }
    for m in &model.members {
        let row = rules.e1.iter().find(|r| r.krate == m.name);
        if row.is_none() {
            out.push(Finding::new(
                &m.name,
                "unknown crate",
                "a workspace member without a row in E1",
            ));
        }
        let mut declared = BTreeSet::new();
        for d in m.deps.iter().filter(|d| is_own(&d.name)) {
            let Some(sec) = section(&d.target) else {
                out.push(Finding::new(
                    &m.name,
                    "extra edge",
                    format!(
                        "{} ({}, {})",
                        d.name,
                        d.kind.word(),
                        d.target.as_deref().unwrap_or("")
                    ),
                ));
                continue;
            };
            if sec != backend(&m.name, &d.name) {
                out.push(Finding::new(
                    &m.name,
                    "extra edge",
                    format!("{} ({}, {})", d.name, d.kind.word(), os_word(sec)),
                ));
                continue;
            }
            if sec.is_none_or(|s| s == os) {
                declared.insert((d.name.clone(), d.kind));
            }
        }
        if let Some(row) = row {
            for (n, k) in &declared {
                if !row.edges.contains(&(n.clone(), *k)) {
                    out.push(Finding::new(
                        &m.name,
                        "extra edge",
                        format!("{n} ({})", k.word()),
                    ));
                }
            }
            for (n, k) in &row.edges {
                let other_backend = backend(&m.name, n).is_some_and(|s| s != os);
                if !declared.contains(&(n.clone(), *k)) && !other_backend {
                    out.push(Finding::new(
                        &m.name,
                        "missing edge",
                        format!("{n} ({})", k.word()),
                    ));
                }
            }
        }
        for d in m.deps.iter().filter(|d| !is_own(&d.name)) {
            if let Some(why) = outside(rules, &m.name, d, os) {
                out.push(Finding::new(&m.name, "outside crate not allowed", why));
            }
        }
    }
    out.extend(tree(model, rules));
    out
}

/// Table O1 for one direct outside dependency; `Some(text)` when no row allows it.
fn outside(rules: &Rules, member: &str, d: &Dep, os: Os) -> Option<String> {
    let Some(sec) = section(&d.target) else {
        return Some(format!(
            "{} (target {})",
            d.name,
            d.target.as_deref().unwrap_or("")
        ));
    };
    if sec.is_some_and(|s| s != os) {
        return None; // the other system's dependency is read on its own pass
    }
    let mut best: Option<String> = None;
    for row in rules.o1.iter().filter(|r| r.krate == d.name) {
        for n in &row.named_by {
            let names = match &n.krate {
                Some(k) => k == member,
                None => member != "xtask",
            };
            if !names {
                continue;
            }
            let why = if n.kind != d.kind {
                Some(format!("kind {}", d.kind.word()))
            } else if n.os != sec {
                Some(format!("target {}", os_word(sec)))
            } else if row
                .version
                .as_ref()
                .is_some_and(|v| d.req != format!("^{v}"))
            {
                Some(format!("version {}", d.req))
            } else if row.default != d.default {
                Some(format!("default {}", if d.default { "on" } else { "off" }))
            } else if let Some(allowed) = &row.features {
                let allowed: BTreeSet<String> = allowed.iter().cloned().collect();
                match d.features.difference(&allowed).next() {
                    Some(f) => Some(format!("feature {f}")),
                    None if d.features != allowed => {
                        let missing: Vec<_> = allowed.difference(&d.features).cloned().collect();
                        Some(format!("feature missing {}", missing.join(", ")))
                    }
                    None => None,
                }
            } else {
                None
            };
            let w = why?;
            best.get_or_insert(format!("{} ({w})", d.name));
        }
    }
    Some(best.unwrap_or_else(|| d.name.clone()))
}

/// Shortest paths from `start` over normal and build edges, never leaving a node named in `stop`.
fn walk(model: &Model, start: &str, stop: &[String]) -> Vec<(String, Vec<String>)> {
    let mut seen = BTreeSet::from([start.to_string()]);
    let mut queue = VecDeque::from([(start.to_string(), vec![start.to_string()])]);
    let mut out = Vec::new();
    while let Some((id, path)) = queue.pop_front() {
        for next in model.edges.get(&id).into_iter().flatten() {
            if !seen.insert(next.clone()) {
                continue;
            }
            let mut p = path.clone();
            p.push(next.clone());
            out.push((next.clone(), p.clone()));
            let name = &model.nodes[next].0;
            if !stop.contains(name) {
                queue.push_back((next.clone(), p));
            }
        }
    }
    out
}

fn via(model: &Model, path: &[String]) -> String {
    path.iter()
        .map(|id| model.nodes[id].0.as_str())
        .collect::<Vec<_>>()
        .join(" -> ")
}

/// Step 5: table F1 and the `windows` rule above table D1.
fn tree(model: &Model, rules: &Rules) -> Vec<Finding> {
    let mut out = Vec::new();
    for row in &rules.f1 {
        let starts: Vec<&String> = match &row.from {
            Some(v) => v.iter().collect(),
            None => rules.e1.iter().map(|r| &r.krate).collect(),
        };
        for s in starts.into_iter().filter(|s| !row.except.contains(s)) {
            let Some(id) = model.member_ids.get(s) else {
                continue;
            };
            for (node, path) in walk(model, id, &row.allowed_below) {
                let name = &model.nodes[&node].0;
                if row.crates.contains(name) {
                    out.push(Finding::new(
                        s,
                        "forbidden in tree",
                        format!("{name} (via {})", via(model, &path)),
                    ));
                }
            }
        }
    }
    let allowed = rules
        .o1
        .iter()
        .find(|r| r.krate == "windows")
        .and_then(|r| r.version.clone());
    if let Some(allowed) = allowed {
        for m in &model.members {
            let id = &model.member_ids[&m.name];
            for (node, path) in walk(
                model,
                id,
                &["fontique".to_string(), "accesskit_windows".to_string()],
            ) {
                let (name, version) = &model.nodes[&node];
                if name == "windows" && !compatible(version, &allowed) {
                    out.push(Finding::new(
                        &m.name,
                        "forbidden in tree",
                        format!("windows {version} (via {})", via(model, &path)),
                    ));
                }
            }
        }
    }
    out
}

/// Cargo's compatible range: same major part, or same minor part below 1.0.
pub fn compatible(version: &str, lowest: &str) -> bool {
    let p = |s: &str| {
        s.split('.')
            .map(|x| x.parse::<u64>().unwrap_or(u64::MAX))
            .collect::<Vec<_>>()
    };
    let (a, b) = (p(version), p(lowest));
    let head = |v: &[u64]| {
        if v[0] == 0 {
            (0, v.get(1).copied().unwrap_or(0))
        } else {
            (v[0], 0)
        }
    };
    head(&a) == head(&b) && a >= b
}
