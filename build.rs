use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_webview2_loader_dll() -> Option<PathBuf> {
    let cargo_home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".cargo")))?;
    let registry_src = cargo_home.join("registry").join("src");
    let entries = fs::read_dir(registry_src).ok()?;
    for index_dir in entries.flatten() {
        let Ok(crates) = fs::read_dir(index_dir.path()) else {
            continue;
        };
        for crate_dir in crates.flatten() {
            let name = crate_dir.file_name().to_string_lossy().to_string();
            if name.starts_with("webview2-com-sys-") {
                let candidate = crate_dir.path().join("x64").join("WebView2Loader.dll");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn target_profile_dir(out_dir: &Path) -> Option<PathBuf> {
    // Walk up until we find the `build` directory, then return its parent (`target/debug` or `target/release`).
    for ancestor in out_dir.ancestors() {
        if ancestor.file_name().and_then(|n| n.to_str()) == Some("build") {
            return ancestor.parent().map(Path::to_path_buf);
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.rc");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_os == "windows" && target_env == "gnu" {
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
        let res_obj = out_dir.join("g-browse-icon.o");

        let status = Command::new("windres")
            .args([
                "assets/app.rc",
                "-O",
                "coff",
                "-o",
                res_obj.to_str().expect("invalid OUT_DIR path"),
            ])
            .status()
            .expect("failed to run windres (ensure MinGW bin is in PATH)");

        assert!(status.success(), "windres failed to compile assets/app.rc");

        println!("cargo:rustc-link-arg-bins={}", res_obj.display());

        // Copy WebView2Loader.dll next to g-browse.exe for local MinGW builds.
        if let (Some(dll_src), Some(profile_dir)) =
            (find_webview2_loader_dll(), target_profile_dir(&out_dir))
        {
            let dll_dst = profile_dir.join("WebView2Loader.dll");
            let _ = fs::copy(&dll_src, &dll_dst);
        }
    }
}
