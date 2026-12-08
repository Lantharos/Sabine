#![cfg(unix)]

use std::{path::Path, process::Command};

#[test]
fn damage_stays_a_few_disjoint_rectangles() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("damage_region");
    std::fs::create_dir_all(&work_dir).unwrap();
    let binary = work_dir.join("damage_region");
    let compiler = std::env::var("CXX").unwrap_or_else(|_| "c++".into());
    let compiled = Command::new(compiler)
        .arg("-std=c++20")
        .arg("-I")
        .arg(crate_dir.join("shared"))
        .arg(crate_dir.join("tests/damage_region.cc"))
        .arg("-o")
        .arg(&binary)
        .status()
        .unwrap();
    assert!(compiled.success(), "the damage region did not compile");
    let ran = Command::new(&binary).status().unwrap();
    assert!(ran.success(), "the damage region lost or overlapped pixels");
}
