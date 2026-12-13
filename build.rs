//! Windows resources for both exes: the version block, the icon and the
//! manifest. On every other platform the build stays as it was.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/tickerbar.ico");
    println!("cargo:rerun-if-changed=assets/tickerbar.manifest");

    #[cfg(windows)]
    embed();
}

/// The two programs and the fields that differ between them.
#[cfg(windows)]
const BINARIES: &[(&str, &str, &str)] = &[
    (
        "tickerbar",
        "Tickerbar - thin always-on-top stock price bar",
        "tickerbar.exe",
    ),
    ("tb-cli", "Tickerbar command line", "tb-cli.exe"),
];

/// Put the block, the icon and the manifest into each program. `winresource`
/// is a Windows-only build dependency, so this only exists on a Windows host.
#[cfg(windows)]
fn embed() {
    use std::env;
    use std::path::PathBuf;

    if env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }

    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let icon = root.join("assets/tickerbar.ico");
    let manifest = root.join("assets/tickerbar.manifest");
    let version = env::var("CARGO_PKG_VERSION").expect("package version");

    for (binary, description, original) in BINARIES {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icon.to_str().expect("icon path"))
            .set_manifest_file(manifest.to_str().expect("manifest path"))
            .set("CompanyName", "opencodepers")
            .set("ProductName", "Tickerbar")
            .set("FileDescription", description)
            .set("LegalCopyright", "MIT, opencodepers")
            .set("FileVersion", &version)
            .set("ProductVersion", &version)
            .set("OriginalFilename", original)
            .set("InternalName", binary)
            .set_language(0x0409);
        // `compile_for` links the block into that one program only.
        if let Err(err) = res.compile_for(binary) {
            panic!("windows resources for {binary}: {err}");
        }
    }
}
