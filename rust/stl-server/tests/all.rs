//! The server's tests as one program: linking one per file took most of a test run. Every
//! file beside this one is a module of it. Only `tools.rs` is a program of its own: it
//! switches AVIF decoding to the helper for its whole process (`isolate_avif`).

mod common;

mod ai;
mod api;
mod archive_tools;
mod auth;
mod backups;
mod components;
mod crawl_safety;
mod dupes;
mod edit;
mod export;
mod files;
mod filters;
mod headers;
mod health;
mod jobs;
mod libraries;
mod limits;
mod maintenance;
mod monitor;
mod parallel;
mod patterns;
mod robustness;
mod search;
mod serve;
mod settings;
mod sync;
mod views;
mod workers;

/// A file without its line above would never run.
#[test]
fn every_test_file_is_a_module() {
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let list = std::fs::read_to_string(here.join("all.rs")).unwrap();
    for entry in std::fs::read_dir(here).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if let Some(stem) = name.strip_suffix(".rs")
            && !["all", "tools"].contains(&stem)
        {
            assert!(list.lines().any(|l| l == format!("mod {stem};")), "tests/{name} has no line in tests/all.rs: its tests do not run");
        }
    }
}
