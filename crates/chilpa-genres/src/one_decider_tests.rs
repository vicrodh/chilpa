//! Whether a record is classical is decided in one place, this crate. A
//! second rule anywhere else is how a song credited "R. Williams" ended up
//! under Vaughan Williams in one view and apart in the next.

use std::path::{Path, PathBuf};

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// The name of the function a line defines, if it defines one.
fn defined(line: &str) -> Option<&str> {
    let after = line.trim_start().split("fn ").nth(1)?;
    let before = line.trim_start().split("fn ").next()?;
    if !before.split_whitespace().all(|word| matches!(word, "pub" | "pub(crate)" | "pub(super)" | "const" | "async" | "unsafe")) {
        return None;
    }
    Some(after.split(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or(""))
}

#[test]
fn only_this_crate_decides_what_is_classical() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates).unwrap().flatten() {
        sources(&entry.path().join("src"), &mut files);
    }
    assert!(files.len() > 100, "the workspace's crates were found under {}", crates.display());
    let mut elsewhere = Vec::new();
    for file in files.iter().filter(|file| !file.starts_with(&own)) {
        let text = std::fs::read_to_string(file).unwrap();
        for (at, line) in text.lines().enumerate() {
            if let Some(name) = defined(line) {
                if name.contains("is_classical") || name.contains("classically") || name.contains("any_classical") {
                    elsewhere.push(format!("{}:{} {name}", file.strip_prefix(&crates).unwrap().display(), at + 1));
                }
            }
        }
    }
    assert!(elsewhere.is_empty(), "classical is decided outside chilpa-genres: {elsewhere:#?}");
}
