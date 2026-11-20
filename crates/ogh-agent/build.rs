//! Windows: embeds the application icon (`app.rc`), which the tray icon
//! also uses. A missing resource compiler only loses the icon.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=../ogh-ui/assets/app.ico");
    if let Err(e) = embed_resource::compile("app.rc", embed_resource::NONE).manifest_optional() {
        println!("cargo:warning=application icon not embedded: {e}");
    }
}
