//! Architectural invariants for `moco-hub` and workspace dependency isolation.
//!
//! implements: jig::rust::prefer-file-modules
//! implements: 092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b@092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b

use std::path::{Path, PathBuf};

fn find_mod_rs(dir: &Path, hits: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            find_mod_rs(&path, hits);
        } else if path.file_name().is_some_and(|name| name == "mod.rs") {
            hits.push(path);
        }
    }
}

#[test]
fn no_mod_rs_files() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut hits = Vec::new();
    find_mod_rs(&src, &mut hits);
    assert!(
        hits.is_empty(),
        "rule jig::rust::prefer-file-modules: offending files: {hits:#?}"
    );
}

#[test]
fn moco_hub_does_not_depend_on_hub_server_in_runtime_deps() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let content = std::fs::read_to_string(&manifest).expect("read moco-hub Cargo.toml");
    let runtime_section = content
        .split("[dev-dependencies]")
        .next()
        .unwrap_or(&content);
    let has_hub_server = runtime_section.lines().any(|line| {
        let trimmed = line.trim();
        trimmed.starts_with("hub ") || trimmed.starts_with("hub=")
    });
    assert!(
        !has_hub_server,
        "moco-hub runtime [dependencies] must never depend on `hub` server internals"
    );
}

#[test]
fn moco_core_and_cells_have_zero_hub_dependency() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("workspace root");

    let mut manifests = vec![workspace_root.join("crates/moco-core/Cargo.toml")];
    for entry in std::fs::read_dir(workspace_root.join("cells")).expect("read cells dir") {
        let entry = entry.expect("dir entry");
        let path = entry.path().join("Cargo.toml");
        if path.exists() {
            manifests.push(path);
        }
    }

    for path in manifests {
        let content = std::fs::read_to_string(&path).expect("read Cargo.toml");
        for forbidden in [
            "hub-protocol",
            "moco-hub",
            "\nhub ",
            "\nhub=",
            "\nnode ",
            "\nnode=",
        ] {
            assert!(
                !content.contains(forbidden),
                "{} must stay free of hub/node dependencies (found `{forbidden}`)",
                path.display()
            );
        }
    }
}
