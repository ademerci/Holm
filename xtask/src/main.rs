//! Developer commands of the workspace (`docs/design/crates.md`). Nothing of the app depends on it.
//!
//! `cargo run -p xtask -- edges` checks the tables E1, O1, F1 and M1 of `crates.md` against the workspace.

#[cfg_attr(not(test), allow(dead_code))] // the deny.toml check runs as a test (crates.md Tests)
mod deny;
mod edges;
mod modules;
#[cfg_attr(not(test), allow(dead_code))] // D1, L1 and the levels are read by tests only
mod tables;
#[cfg(test)]
mod tests;

use cargo_metadata::MetadataCommand;
use edges::{Finding, Model};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tables::Os;

const TARGETS: [(Os, &str, &str); 2] = [
    (Os::Windows, "x86_64-pc-windows-msvc", "windows"),
    (Os::Linux, "x86_64-unknown-linux-gnu", "linux"),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lies in the workspace")
        .to_path_buf()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("edges") => edges_command(&root()),
        _ => {
            eprintln!("usage: cargo run -p xtask -- edges");
            ExitCode::from(2)
        }
    }
}

fn edges_command(root: &Path) -> ExitCode {
    let mut models = Vec::new();
    let mut failed = false;
    for (os, triple, _) in TARGETS {
        let meta = MetadataCommand::new()
            .current_dir(root)
            .other_options(
                ["--locked", "--offline", "--filter-platform", triple]
                    .map(String::from)
                    .to_vec(),
            )
            .exec();
        match meta {
            Ok(m) => match Model::from_metadata(&m) {
                Some(model) => models.push((os, model)),
                None => failed = true,
            },
            Err(e) => {
                eprintln!("{e}");
                failed = true;
            }
        }
    }
    if failed {
        println!("xtask edges: metadata failed");
        return ExitCode::FAILURE;
    }
    let md = std::fs::read_to_string(root.join("docs/design/crates.md")).unwrap_or_default();
    let lines = run(&md, &models);
    for l in &lines {
        println!("{l}");
    }
    if lines.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The whole check over the models of both targets: the sorted finding lines, each once.
pub fn run(md: &str, models: &[(Os, Model)]) -> Vec<String> {
    let rules = match tables::rules(md) {
        Ok(r) => r,
        Err(bad) => {
            return bad
                .iter()
                .map(|t| Finding::new("", "table unreadable", *t).line())
                .collect();
        }
    };
    let per: Vec<(Os, BTreeSet<Finding>)> = models
        .iter()
        .map(|(os, m)| (*os, edges::check(m, &rules, *os).into_iter().collect()))
        .collect();
    let mut all: BTreeSet<(String, String)> = BTreeSet::new();
    for (os, set) in &per {
        for f in set {
            let everywhere = per.iter().all(|(_, s)| s.contains(f));
            let suffix = if everywhere {
                String::new()
            } else {
                format!(
                    " ({})",
                    TARGETS.iter().find(|t| t.0 == *os).map_or("", |t| t.2)
                )
            };
            all.insert((f.krate.clone(), f.line() + &suffix));
        }
    }
    if let Some((_, m)) = models.first() {
        for row in &rules.m1 {
            if let Some(member) = m.members.iter().find(|x| x.name == row.krate) {
                for f in modules::check(&member.dir.join("src"), row) {
                    all.insert((f.krate.clone(), f.line()));
                }
            }
        }
    }
    all.into_iter().map(|(_, l)| l).collect()
}
