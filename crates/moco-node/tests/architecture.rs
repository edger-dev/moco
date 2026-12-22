//! Architectural invariants for `moco-node` (zero `kudo` dependency, no `mod.rs`).
//!
//! implements: jig::rust::prefer-file-modules
//! implements: 62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76@62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76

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
fn moco_node_has_zero_kudo_dependency() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let content = std::fs::read_to_string(&manifest).expect("read moco-node Cargo.toml");
    let lower = content.to_ascii_lowercase();
    assert!(
        !lower.contains("kudo-") && !lower.contains("\nkudo "),
        "moco-node must have ZERO dependency on kudo"
    );
}
