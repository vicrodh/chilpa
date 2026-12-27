//! Covers that move, as their own QML module (`app.chilpa.motion.covers`):
//! the bridge that receives each frame and the item that hands it to the
//! renderer. Each shell crate stays inside the shell's budgets (ADR-001).
use cxx_qt_build::{CxxQtBuilder, Interface, QmlModule};
use std::path::{Path, PathBuf};

fn files(dir: &str, keep: &dyn Fn(&Path) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut pending = vec![PathBuf::from(dir)];
    pending.retain(|p| p.is_dir());
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next).expect("the directory is readable") {
            let path = entry.expect("the entry is readable").path();
            if path.is_dir() {
                pending.push(path);
            } else if keep(&path) {
                out.push(path.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

fn main() {
    let qml = files("qml", &|p| p.extension().is_some_and(|e| e == "qml"));
    let bridges = files("src/bridge", &|p| p.extension().is_some_and(|e| e == "rs"));
    // A layer's `qmldir` declares its singletons.
    let mut resources = files("qml", &|p| p.file_name().is_some_and(|n| n == "qmldir"));
    resources.extend(files("assets", &|p| p.extension().is_some_and(|e| e == "qsb")));
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=qml");
    println!("cargo:rerun-if-changed=src/bridge");
    println!("cargo:rerun-if-changed=cxx");
    CxxQtBuilder::library(Interface::default())
        .qobject_header("cxx/moving_surface.h")
        .qobject_header("cxx/film_surface.h")
        .qt_module("Gui")
        .qt_module("Qml")
        .qt_module("Quick")
        .qml_module(QmlModule {
            uri: "app.chilpa.motion.covers",
            rust_files: &bridges,
            qml_files: &qml,
            qrc_files: &resources,
            ..Default::default()
        })
        .cc_builder(|cc| {
            cc.file("cxx/moving_surface.cpp").file("cxx/film_surface.cpp");
        })
        .build();
}
