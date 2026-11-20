//! Windows: embeds the application icon (`app.rc`).
//!
//! Linux: link shim for Linux hosts that ship the xkbcommon-x11 runtime library but
//! not its development symlink (`libxkbcommon-x11.so`), e.g. minimal WSL2
//! images. GPUI's X11 backend links `-lxkbcommon-x11`; when only
//! `libxkbcommon-x11.so.0` exists we point a private symlink at it instead of
//! requiring a system package.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(target_os = "linux")]
    shim("xkbcommon-x11");
    windows_icon();
}

/// Embeds the application icon when building for Windows (also when
/// cross-compiling with mingw). A missing resource compiler only loses the
/// icon, it does not fail the build.
fn windows_icon() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");
    if let Err(e) = embed_resource::compile("app.rc", embed_resource::NONE).manifest_optional() {
        println!("cargo:warning=application icon not embedded: {e}");
    }
}

#[cfg(target_os = "linux")]
fn shim(lib: &str) {
    use std::path::{Path, PathBuf};

    let dirs = [
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
        "/usr/lib64",
        "/usr/lib",
    ];
    let dev_name = format!("lib{lib}.so");
    if dirs.iter().any(|d| Path::new(d).join(&dev_name).exists()) {
        return;
    }
    let Some(runtime) = dirs
        .iter()
        .map(|d| Path::new(d).join(format!("{dev_name}.0")))
        .find(|p| p.exists())
    else {
        return;
    };
    let Some(out_dir) = std::env::var_os("OUT_DIR").map(PathBuf::from) else {
        return;
    };
    let shim_dir = out_dir.join("link-shim");
    if std::fs::create_dir_all(&shim_dir).is_err() {
        return;
    }
    let link = shim_dir.join(&dev_name);
    let _ = std::fs::remove_file(&link);
    if std::os::unix::fs::symlink(&runtime, &link).is_ok() {
        println!("cargo:rustc-link-search=native={}", shim_dir.display());
    }
}
