fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Linux-only: link against the user-space sysroot (.sysroot).
    // On Windows/macOS this build script does nothing (GPUI uses DirectWrite/Metal there).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.sysroot/usr/lib/x86_64-linux-gnu");
        let dir = dir.canonicalize().unwrap_or(dir);
        println!("cargo:rustc-link-search=native={}", dir.display());
        println!("cargo:rustc-link-arg=-Wl,--disable-new-dtags");
        println!("cargo:rustc-link-arg=-Wl,-rpath,{}", dir.display());
    }
}
