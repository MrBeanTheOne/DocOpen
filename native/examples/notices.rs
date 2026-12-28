//! Writes ../THIRD-PARTY-NOTICES.md: every library in the program, with its licence.
//!   cargo run --example notices     after changing dependencies
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::process::Command;

const TARGET: &str = "x86_64-pc-windows-msvc";

fn main() {
    let out = Command::new("cargo").args(["metadata", "--format-version", "1", "--filter-platform", TARGET]).output().expect("cargo");
    let meta: Value = serde_json::from_slice(&out.stdout).expect("metadata");
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let packages: HashMap<String, Value> = list(&meta["packages"]).into_iter().map(|p| (text(&p["id"]), p)).collect();
    let nodes: HashMap<String, Value> = list(&meta["resolve"]["nodes"]).into_iter().map(|n| (text(&n["id"]), n)).collect();

    // What ends up in the program: not what only builds or tests it.
    let root = text(&meta["resolve"]["root"]);
    let (mut seen, mut todo) = (HashSet::new(), vec![root.clone()]);
    while let Some(id) = todo.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        for d in list(&nodes[&id]["deps"]) {
            let linked = list(&d["dep_kinds"]).iter().any(|k| k["kind"].is_null());
            let macros = list(&packages[&text(&d["pkg"])]["targets"]).iter().any(|t| list(&t["kind"]).iter().any(|k| k == "proc-macro"));
            if linked && !macros {
                todo.push(text(&d["pkg"]));
            }
        }
    }
    seen.remove(&root);

    let mut names: Vec<(String, String, String)> = vec![];
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new(); // the same text only once
    let mut missing = vec![];
    for p in seen.iter().map(|id| &packages[id]) {
        let (name, version, licence) = (text(&p["name"]), text(&p["version"]), text(&p["license"]));
        let folder = Path::new(p["manifest_path"].as_str().unwrap()).parent().unwrap().to_owned();
        let files = std::fs::read_dir(&folder).unwrap().flatten().filter(|f| {
            let n = f.file_name().to_string_lossy().to_uppercase();
            ["LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"].iter().any(|k| n.starts_with(k))
        });
        let mut any = false;
        for f in files.filter(|f| f.path().is_file()) {
            let t = String::from_utf8_lossy(&std::fs::read(f.path()).unwrap()).replace('\r', "");
            let t: Vec<_> = t.trim().lines().map(str::trim_end).collect();
            texts.entry(t.join("\n")).or_default().push(format!("{name} {version}"));
            any = true;
        }
        if !any {
            let authors: Vec<_> = list(&p["authors"]).iter().map(text).collect();
            let by = if authors.is_empty() { format!("the {name} authors") } else { authors.join(", ") };
            missing.push(format!("- {name} {version}, by {by}: {licence}\n"));
        }
        names.push((name, version, licence));
    }
    names.sort();
    missing.sort();

    let mut md = String::from(
        "# Third-party notices\n\nDocOpen contains the open-source libraries below. Each belongs to its authors and is used\n\
         under its own licence; the full texts follow. Made by `cargo run --example notices`.\n\n| Library | Version | Licence |\n|---|---|---|\n",
    );
    names.iter().for_each(|(n, v, l)| md += &format!("| [{n}](https://crates.io/crates/{n}) | {v} | {l} |\n"));
    if !missing.is_empty() {
        md += &format!("\nThese come without a licence file of their own; the texts of the licences they name are below.\n\n{}", missing.concat());
    }
    let mut texts: Vec<_> = texts.into_iter().collect();
    texts.iter_mut().for_each(|t| {
        t.1.sort();
        t.1.dedup();
    });
    texts.sort_by(|a, b| a.1.cmp(&b.1));
    for (t, who) in &texts {
        md += &format!("\n---\n\n**{}**\n\n```text\n{t}\n```\n", who.join(", "));
    }
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/../THIRD-PARTY-NOTICES.md"), &md).unwrap();
    println!("{} libraries, {} licence texts, {} KB; {} without a file", names.len(), texts.len(), md.len() / 1024, missing.len());
}
