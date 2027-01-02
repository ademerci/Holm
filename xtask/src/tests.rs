//! Tests of `crates.md` *Tests*: small fake metadata, a small table file, and the real files of the repository.

use crate::edges::{Model, compatible};
use crate::tables::Os;
use crate::{deny, modules, run, tables};
use std::fs;
use std::path::PathBuf;

const MD: &str = "
### Table E1: edges

| Crate | Level | N | B | D |
| --- | --- | --- | --- | --- |
| `holm-base` | 0 | — | — | — |
| `holm-data` | 2 | base | — | — |
| `holm-platform-windows` | 2 | base | — | — |
| `holm-platform-linux` | 2 | base | — | — |
| `holm-core` | 4 | base, data | — | — |
| `holm` | 5 | base, core, platform-windows, platform-linux | — | — |
| `xtask` | — | — | — | — |

### Table O1: outside crates

| Outside crate | Version | Seen | Named by | Default | Features | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `thiserror` | 2.0.21 | 2026-09-23 | * | on | — |  |
| `ureq` | 3.6.0 | 2026-12-05 | data | off | json |  |
| `windows` | 0.101.0 | 2026-11-30 | platform-windows (windows) | off | any |  |
| `fontique` | not read | not read | holm | on | — |  |
| `helper` | not read | not read | data, holm | on | — |  |

### Table F1: forbidden

| Outside crates | Not reachable from | Except | Allowed below | Notes |
| --- | --- | --- | --- | --- |
| `ring` | * | — | — |  |

### Table M1: modules

| Crate | Areas | Shared | Extra uses |
| --- | --- | --- | --- |
| `holm-core` | chat, beam | common | — |
";

/// A dependency: name (or `name@version` for an outside crate), kind (`""`, `"build"`, `"dev"`), target, req,
/// default features, features.
#[derive(Clone)]
struct D(
    &'static str,
    &'static str,
    Option<&'static str>,
    &'static str,
    bool,
    &'static [&'static str],
);

fn d(name: &'static str) -> D {
    D(name, "", None, "^0.0.0", true, &[])
}

struct Fake {
    pkgs: Vec<(String, String, bool, Vec<D>)>, // name, version, member, deps
    root: PathBuf,
}

impl Fake {
    fn new() -> Fake {
        let mut f = Fake {
            pkgs: Vec::new(),
            root: PathBuf::from("/w"),
        };
        f.member("holm-base", vec![]);
        f.member(
            "holm-data",
            vec![
                d("holm-base"),
                D("ureq@3.6.0", "", None, "^3.6.0", false, &["json"]),
            ],
        );
        f.member(
            "holm-platform-windows",
            vec![
                d("holm-base"),
                D(
                    "windows@0.101.0",
                    "",
                    Some("cfg(windows)"),
                    "^0.101.0",
                    false,
                    &["Win32_Foundation"],
                ),
            ],
        );
        f.member("holm-platform-linux", vec![d("holm-base")]);
        f.member("holm-core", vec![d("holm-base"), d("holm-data")]);
        f.member(
            "holm",
            vec![
                d("holm-base"),
                d("holm-core"),
                D(
                    "holm-platform-windows",
                    "",
                    Some("cfg(windows)"),
                    "*",
                    true,
                    &[],
                ),
                D(
                    "holm-platform-linux",
                    "",
                    Some("cfg(target_os = \"linux\")"),
                    "*",
                    true,
                    &[],
                ),
            ],
        );
        f.member("xtask", vec![]);
        f.outside("ureq", "3.6.0", vec![]);
        f.outside("windows", "0.101.0", vec![]);
        f
    }
    fn member(&mut self, n: &str, deps: Vec<D>) {
        self.pkgs.retain(|p| p.0 != n);
        self.pkgs.push((n.into(), "0.0.0".into(), true, deps));
    }
    fn outside(&mut self, n: &str, v: &str, deps: Vec<D>) {
        self.pkgs.push((n.into(), v.into(), false, deps));
    }
    fn deps(&mut self, n: &str) -> &mut Vec<D> {
        &mut self.pkgs.iter_mut().find(|p| p.0 == n).unwrap().3
    }
    fn id(&self, spec: &str) -> String {
        let (n, v) = spec.split_once('@').unwrap_or((spec, ""));
        let p = self
            .pkgs
            .iter()
            .find(|p| p.0 == n && (v.is_empty() || p.1 == v))
            .unwrap_or_else(|| panic!("{spec}"));
        format!("{}@{}", p.0, p.1)
    }
    fn json(&self) -> String {
        let s = |x: &str| format!("\"{}\"", x.replace('\\', "\\\\").replace('"', "\\\""));
        let opt = |x: Option<&str>| x.map_or("null".to_string(), s);
        let kind = |k: &str| {
            if k.is_empty() {
                "null".to_string()
            } else {
                s(k)
            }
        };
        let mut packages = Vec::new();
        let mut nodes = Vec::new();
        for (n, v, member, deps) in &self.pkgs {
            let id = format!("{n}@{v}");
            let dir = if *member {
                self.root.join(n)
            } else {
                self.root.join("registry").join(n)
            };
            let ds: Vec<String> = deps
                .iter()
                .map(|D(dn, k, t, req, def, feats)| {
                    let name = dn.split('@').next().unwrap();
                    let fs: Vec<String> = feats.iter().map(|f| s(f)).collect();
                    format!(
                        "{{\"name\":{},\"source\":null,\"req\":{},\"kind\":{},\"optional\":false,\"uses_default_features\":{def},\"features\":[{}],\"target\":{},\"rename\":null,\"registry\":null}}",
                        s(name), s(req), kind(k), fs.join(","), opt(*t)
                    )
                })
                .collect();
            packages.push(format!(
                "{{\"name\":{},\"version\":{},\"id\":{},\"source\":null,\"dependencies\":[{}],\"targets\":[],\"features\":{{}},\"manifest_path\":{}}}",
                s(n), s(v), s(&id), ds.join(","), s(&dir.join("Cargo.toml").to_string_lossy())
            ));
            let nd: Vec<String> = deps
                .iter()
                .map(|D(dn, k, t, ..)| {
                    let pid = self.id(dn);
                    format!(
                        "{{\"name\":{},\"pkg\":{},\"dep_kinds\":[{{\"kind\":{},\"target\":{}}}]}}",
                        s(dn.split('@').next().unwrap()),
                        s(&pid),
                        kind(k),
                        opt(*t)
                    )
                })
                .collect();
            let ids: Vec<String> = deps.iter().map(|D(dn, ..)| s(&self.id(dn))).collect();
            nodes.push(format!(
                "{{\"id\":{},\"deps\":[{}],\"dependencies\":[{}],\"features\":[]}}",
                s(&id),
                nd.join(","),
                ids.join(",")
            ));
        }
        let members: Vec<String> = self
            .pkgs
            .iter()
            .filter(|p| p.2)
            .map(|p| s(&format!("{}@{}", p.0, p.1)))
            .collect();
        format!(
            "{{\"packages\":[{}],\"workspace_members\":[{}],\"resolve\":{{\"nodes\":[{}],\"root\":null}},\"workspace_root\":\"/w\",\"target_directory\":\"/w/target\",\"version\":1}}",
            packages.join(","),
            members.join(","),
            nodes.join(",")
        )
    }
    fn model(&self) -> Model {
        let m = cargo_metadata::MetadataCommand::parse(self.json()).expect("fake metadata parses");
        Model::from_metadata(&m).expect("fake metadata has a resolve")
    }
    fn check(&self) -> Vec<String> {
        run(
            MD,
            &[(Os::Windows, self.model()), (Os::Linux, self.model())],
        )
    }
}

fn has(lines: &[String], want: &str) {
    assert!(
        lines.iter().any(|l| l == want),
        "missing `{want}` in {lines:#?}"
    );
}

#[test]
fn clean_fake_has_no_finding() {
    assert_eq!(Fake::new().check(), Vec::<String>::new());
}

#[test]
fn extra_edge() {
    let mut f = Fake::new();
    f.deps("holm-base").push(d("holm-data"));
    has(&f.check(), "holm-base: extra edge: holm-data (normal)");
}

#[test]
fn missing_edge() {
    let mut f = Fake::new();
    f.deps("holm-core").retain(|x| x.0 != "holm-data");
    has(&f.check(), "holm-core: missing edge: holm-data (normal)");
}

#[test]
fn development_edge() {
    let mut f = Fake::new();
    f.deps("holm-core")
        .push(D("holm-base", "dev", None, "*", true, &[]));
    has(&f.check(), "holm-core: extra edge: holm-base (development)");
}

#[test]
fn forbidden_crate_three_levels_deep() {
    let mut f = Fake::new();
    f.outside("ring", "0.17.0", vec![]);
    f.outside("deeper", "1.0.0", vec![d("ring")]);
    f.outside("helper", "1.0.0", vec![d("deeper")]);
    f.deps("holm-data")
        .push(D("helper", "", None, "*", true, &[]));
    let lines = f.check();
    has(
        &lines,
        "holm-data: forbidden in tree: ring (via holm-data -> helper -> deeper -> ring)",
    );
    has(
        &lines,
        "holm-core: forbidden in tree: ring (via holm-core -> holm-data -> helper -> deeper -> ring)",
    );
}

#[test]
fn feature_not_allowed() {
    let mut f = Fake::new();
    f.deps("holm-data")[1] = D("ureq@3.6.0", "", None, "^3.6.0", false, &["json", "gzip"]);
    has(
        &f.check(),
        "holm-data: outside crate not allowed: ureq (feature gzip)",
    );
}

#[test]
fn outside_crate_rules() {
    let mut f = Fake::new();
    f.deps("holm-core")
        .push(D("ureq@3.6.0", "", None, "^3.6.0", false, &["json"]));
    f.deps("holm-data")[1] = D("ureq@3.6.0", "", None, "^3.5", false, &["json"]);
    f.deps("holm-platform-windows")[1] = D("windows@0.101.0", "", None, "^0.101.0", false, &[]);
    let lines = f.check();
    has(&lines, "holm-core: outside crate not allowed: ureq");
    has(
        &lines,
        "holm-data: outside crate not allowed: ureq (version ^3.5)",
    );
    has(
        &lines,
        "holm-platform-windows: outside crate not allowed: windows (target no target section)",
    );
}

#[test]
fn member_without_row() {
    let mut f = Fake::new();
    f.member("holm-extra", vec![]);
    has(
        &f.check(),
        "holm-extra: unknown crate: a workspace member without a row in E1",
    );
}

#[test]
fn row_without_member() {
    let mut f = Fake::new();
    f.pkgs.retain(|p| p.0 != "holm-platform-linux");
    f.deps("holm").retain(|x| x.0 != "holm-platform-linux");
    let lines = f.check();
    has(
        &lines,
        "holm-platform-linux: missing crate: a row of E1 without a workspace member",
    );
    // The program's Linux backend edge is missing on the Linux target only.
    has(
        &lines,
        "holm: missing edge: holm-platform-linux (normal) (linux)",
    );
}

#[test]
fn backend_edge_outside_its_section() {
    let mut f = Fake::new();
    f.deps("holm")[2] = D("holm-platform-windows", "", None, "*", true, &[]);
    has(
        &f.check(),
        "holm: extra edge: holm-platform-windows (normal, no target section)",
    );
}

#[test]
fn second_windows_version_without_fontique() {
    let mut f = Fake::new();
    f.outside("windows", "0.62.2", vec![]);
    f.outside("fontique", "0.1.0", vec![d("windows@0.62.2")]);
    f.deps("holm").push(D("fontique", "", None, "*", true, &[]));
    assert_eq!(
        f.check(),
        Vec::<String>::new(),
        "through fontique the old version is allowed"
    );
    f.outside("accesskit_windows", "0.1.0", vec![d("windows@0.62.2")]);
    f.deps("holm")
        .push(D("accesskit_windows", "", None, "*", true, &[]));
    // accesskit_windows is not in this fake's O1; only the windows rule is checked here
    assert!(
        !f.check().iter().any(|l| l.contains("forbidden in tree")),
        "accesskit_windows is the second allowed path"
    );
    f.outside("helper", "1.0.0", vec![d("windows@0.62.2")]);
    f.deps("holm").push(D("helper", "", None, "*", true, &[]));
    has(
        &f.check(),
        "holm: forbidden in tree: windows 0.62.2 (via holm -> helper -> windows)",
    );
}

fn temp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("xtask-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    p
}

fn write(p: &std::path::Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

#[test]
fn area_that_uses_another_and_unknown_folder() {
    let mut f = Fake::new();
    f.root = temp("areas");
    let src = f.root.join("holm-core/src");
    write(&src.join("lib.rs"), "mod chat; mod beam; mod common;");
    write(
        &src.join("chat/mod.rs"),
        "mod send;\nuse crate::common::Id;\n// crate::beam in a comment\nconst S: &str = \"crate::beam\";",
    );
    write(
        &src.join("chat/send.rs"),
        "use super::super::beam::Offer;\n#[cfg(test)]\nmod tests { use super::*; }",
    );
    write(
        &src.join("beam/mod.rs"),
        "use crate::{common, chat::{self, X}};",
    );
    write(&src.join("common/mod.rs"), "pub struct Id;");
    write(&src.join("misc/mod.rs"), "");
    let lines = f.check();
    fs::remove_dir_all(&f.root).unwrap();
    assert_eq!(
        lines,
        vec![
            "holm-core: area uses area: beam -> chat",
            "holm-core: area uses area: chat -> beam",
            "holm-core: unknown folder: src/misc",
        ]
    );
}

#[test]
fn area_written_as_a_file_and_shared_circle() {
    let root = temp("circle");
    let src = root.join("src");
    write(&src.join("chat.rs"), "");
    write(&src.join("a.rs"), "use crate::b::X;");
    write(&src.join("b/mod.rs"), "use crate::a::Y;");
    let row = tables::M1 {
        krate: "holm-x".into(),
        areas: vec!["chat".into()],
        shared: vec!["a.rs".into(), "b".into()],
        extra: vec![],
    };
    let lines: Vec<String> = modules::check(&src, &row)
        .iter()
        .map(|f| f.line())
        .collect();
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        lines,
        vec![
            "holm-x: unknown folder: src/chat.rs (an area is a folder)",
            "holm-x: module circle: a -> b -> a"
        ]
    );
}

#[test]
fn super_paths_leave_by_depth() {
    let names = |src: &str, depth| modules::uses(src, depth).0;
    assert_eq!(names("use super::x;", 0), vec!["x"]);
    assert!(names("use super::x;", 1).is_empty());
    assert_eq!(names("use super::super::{x, y::z};", 1), vec!["x", "y"]);
    assert!(names("mod t { use super::*; }", 0).is_empty());
    assert_eq!(names("mod t { use super::super::q; }", 0), vec!["q"]);
    assert!(
        names(
            "let s = r#\"crate::x\"#; let c = '\"'; fn f<'a>() {} pub(crate) fn g() {} $crate::y",
            0
        )
        .is_empty()
    );
    assert_eq!(
        modules::uses(
            "use crate as root; extern crate self as me; extern crate alloc;",
            0
        )
        .1
        .len(),
        2
    );
}

#[test]
fn unreadable_table_and_every_check_runs_to_the_end() {
    let bad = MD.replace(
        "| `holm-core` | 4 | base, data |",
        "| `holm-core` | 4 | base, nothing |",
    );
    assert_eq!(
        run(&bad, &[(Os::Windows, Fake::new().model())]),
        vec!["table unreadable: E1"]
    );
    let gone = MD.replace("### Table F1", "### Table F9");
    assert_eq!(
        run(&gone, &[(Os::Windows, Fake::new().model())]),
        vec!["table unreadable: F1"]
    );

    let mut f = Fake::new();
    f.deps("holm-base").push(d("holm-data"));
    f.deps("holm-core").retain(|x| x.0 != "holm-data");
    f.member("holm-extra", vec![]);
    f.deps("holm-data")[1] = D("ureq@3.6.0", "", None, "^3.6.0", false, &["json", "gzip"]);
    let lines = f.check();
    assert_eq!(lines.len(), 4, "{lines:#?}");
}

#[test]
fn version_ranges() {
    assert!(compatible("0.101.3", "0.101.0"));
    assert!(!compatible("0.62.2", "0.101.0"));
    assert!(compatible("2.1.0", "2.0.21"));
    assert!(!compatible("2.0.20", "2.0.21"));
}

fn real(path: &str) -> String {
    fs::read_to_string(crate::root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
fn real_tables_all_parse() {
    let md = real("docs/design/crates.md");
    let rules = tables::rules(&md).expect("E1, O1, F1 and M1 parse");
    assert_eq!(rules.e1.len(), 18);
    assert!(tables::d1(&md).is_some_and(|d| !d.is_empty()), "D1 parses");
    assert!(tables::l1(&md).is_some_and(|l| !l.is_empty()), "L1 parses");
}

#[test]
fn real_edges_go_down_the_levels() {
    let rules = tables::rules(&real("docs/design/crates.md")).unwrap();
    for r in &rules.e1 {
        for (to, _) in &r.edges {
            let lt = rules
                .e1
                .iter()
                .find(|x| &x.krate == to)
                .and_then(|x| x.level);
            assert!(
                matches!((r.level, lt), (Some(a), Some(b)) if a > b),
                "{} (level {:?}) -> {to} (level {lt:?})",
                r.krate,
                r.level
            );
        }
    }
}

#[test]
fn real_deny_toml_matches_l1_and_d1() {
    let md = real("docs/design/crates.md");
    let problems = deny::problems(
        &real("deny.toml"),
        &tables::l1(&md).unwrap(),
        &tables::d1(&md).unwrap(),
        deny::today(),
    );
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn deny_toml_problems_are_found() {
    let l1 = vec!["MIT".to_string()];
    let d1 = vec!["windows".to_string()];
    let today = deny::parse_date("2026-12-31").unwrap();
    let good = "[licenses]\nallow = [\"MIT\"]\n[bans]\nskip = [{ crate = \"windows@0.62.2\", reason = \"fontique\" }]\n[advisories]\nignore = [{ id = \"RUSTSEC-0000-0000\", reason = \"not our use; until 2027-01-31\" }]\n";
    assert_eq!(deny::problems(good, &l1, &d1, today), Vec::<String>::new());
    let bad = good
        .replace("\"MIT\"]", "\"MIT\", \"GPL-3.0\"]")
        .replace("windows@0.62.2", "x11rb@0.13")
        .replace("2027-01-31", "2026-12-30");
    assert_eq!(deny::problems(&bad, &l1, &d1, today).len(), 3);
    let loose = good.replace(
        "ignore = [{ id = \"RUSTSEC-0000-0000\", reason = \"not our use; until 2027-01-31\" }]",
        "ignore = [\"RUSTSEC-0000-0000\"]",
    );
    assert_eq!(deny::problems(&loose, &l1, &d1, today).len(), 1);
}

#[test]
fn optional_dependency_only_when_switched_on() {
    use crate::edges::optional_on;
    let table: std::collections::BTreeMap<String, Vec<String>> = [
        ("alloc", vec!["ring?/alloc"]),
        ("ring", vec!["dep:ring"]),
        ("full", vec!["serde/std"]),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.into_iter().map(String::from).collect()))
    .collect();
    let on = |e: &[&str], d| {
        optional_on(
            &table,
            &e.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            d,
        )
    };
    assert!(
        !on(&["alloc"], "ring"),
        "a weak feature does not build ring"
    );
    assert!(on(&["alloc", "ring"], "ring"));
    assert!(on(&["full"], "serde"));
    assert!(
        on(&["log"], "log"),
        "implicit feature of an optional dependency"
    );
    assert!(!on(&[], "serde"));
}
