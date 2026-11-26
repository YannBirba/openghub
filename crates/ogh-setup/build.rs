//! Packs the folder named by `OGH_SETUP_PAYLOAD` (the Windows package:
//! ogh-ui.exe, ogh-agent.exe, locales/…) into `$OUT_DIR/payload.bin`.
//! Unset: an empty payload (workspace builds and tests).

include!("src/archive.rs");

fn walk(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<(String, Vec<u8>)>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).expect("payload folder").flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let path = e.path();
        if path.is_dir() {
            walk(root, &path, out);
        } else {
            let rel = path.strip_prefix(root).expect("inside").to_string_lossy().replace('\\', "/");
            out.push((rel, std::fs::read(&path).expect("payload file")));
        }
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=OGH_SETUP_PAYLOAD");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("payload.bin");
    let mut files = Vec::new();
    if let Some(dir) = std::env::var_os("OGH_SETUP_PAYLOAD") {
        let dir = std::path::PathBuf::from(dir);
        println!("cargo:rerun-if-changed={}", dir.display());
        walk(&dir, &dir, &mut files);
    }
    std::fs::write(out, pack(&files)).expect("payload.bin");
}
