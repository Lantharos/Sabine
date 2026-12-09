use std::{
    env,
    fmt::Write,
    path::{Path, PathBuf},
};

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("shared");
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let mut files = Vec::new();
    collect(&root, &mut files);
    files.sort();
    let mut hash = 0xcbf29ce484222325u64;
    let mut table = String::from("pub(crate) const HOST_FILES: &[(&str, &[u8])] = &[\n");
    for path in files {
        let name = path
            .strip_prefix(&root)
            .unwrap()
            .components()
            .map(|component| component.as_os_str().to_str().unwrap())
            .collect::<Vec<_>>()
            .join("/");
        if !matches_target(&name, &target_os) {
            continue;
        }
        let body = std::fs::read(&path).unwrap();
        hash_bytes(&mut hash, name.as_bytes());
        hash_bytes(&mut hash, &[0xff]);
        hash_bytes(&mut hash, &body);
        let path = path.to_str().unwrap();
        writeln!(table, "    ({name:?}, include_bytes!({path:?})),").unwrap();
    }
    table.push_str("];\n");
    writeln!(
        table,
        "pub(crate) const HOST_FILES_HASH: u64 = 0x{hash:016x};"
    )
    .unwrap();
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("host_files.rs");
    std::fs::write(output, table).unwrap();
}

fn matches_target(name: &str, target_os: &str) -> bool {
    let other_platform = |folder: &str| {
        name.starts_with(&format!("{folder}/")) || name.contains(&format!("/{folder}/"))
    };
    if target_os != "linux" && other_platform("linux") {
        return false;
    }
    if target_os != "macos" && other_platform("macos") {
        return false;
    }
    if target_os != "windows" && other_platform("windows") {
        return false;
    }
    if target_os == "windows" && name == "osr/paint/shared_memory_posix.cc" {
        return false;
    }
    true
}

fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = (*hash).wrapping_mul(0x100000001b3);
    }
}

fn collect(directory: &Path, files: &mut Vec<PathBuf>) {
    println!("cargo:rerun-if-changed={}", directory.display());
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, files);
        } else {
            files.push(path);
        }
    }
}
