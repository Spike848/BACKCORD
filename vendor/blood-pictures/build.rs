//! Links `backcord_pictures.lib`, made from `pictures/` by
//! `scripts/build-blood.ps1`, so that a build needs no Blood compiler.

fn main() {
    println!("cargo:rerun-if-changed=backcord_pictures.lib");
    let var = |name| std::env::var(name).unwrap_or_default();
    if var("CARGO_CFG_TARGET_OS") != "windows"
        || var("CARGO_CFG_TARGET_ENV") != "msvc"
        || var("CARGO_CFG_TARGET_ARCH") != "x86_64"
    {
        return;
    }
    println!(
        "cargo:rustc-link-search=native={}",
        var("CARGO_MANIFEST_DIR")
    );
    println!("cargo:rustc-link-lib=static=backcord_pictures");
    for library in ["kernel32", "synchronization", "legacy_stdio_definitions"] {
        println!("cargo:rustc-link-lib=dylib={library}");
    }
}
