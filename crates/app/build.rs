fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Linux-only: link against the optional user-space sysroot if present.
    // Windows/macOS use the system-native GPUI backend and need no linker hints.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.sysroot/usr/lib/x86_64-linux-gnu");
        if dir.exists() {
            let dir = dir.canonicalize().unwrap_or(dir);
            println!("cargo:rustc-link-search=native={}", dir.display());
            println!("cargo:rustc-link-arg=-Wl,--disable-new-dtags");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", dir.display());
        }
    }
    // Windows: embed the app icon as resource ID 1, which GPUI's Windows
    // platform loads for the window class (title bar + taskbar button).
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/sm_hub.rc");
        println!("cargo:rerun-if-changed=assets/icons/sm_hub.ico");
        embed_resource::compile("assets/sm_hub.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
