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

fn find_msvc_rc() -> Option<PathBuf> {
    if let Ok(output) = Command::new("where.exe").arg("rc.exe").output()
        && output.status.success()
        && let Some(first) = String::from_utf8_lossy(&output.stdout).lines().next()
    {
        let p = PathBuf::from(first.trim());
        if p.is_file() {
            return Some(p);
        }
    }

    // Fallback: search standard Windows 10/11 SDK locations (GitHub Actions windows-latest).
    let kits_roots = [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ];
    for root in kits_roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        let mut versions: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        versions.sort();
        for dir in versions.into_iter().rev() {
            let candidate = dir.join("x64").join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.rc");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_os != "windows" {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));

    if target_env == "gnu" {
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
    } else if target_env == "msvc" {
        let res_file = out_dir.join("g-browse-icon.res");
        let rc = find_msvc_rc().expect("failed to locate Windows SDK rc.exe for MSVC icon build");

        let status = Command::new(rc)
            .args([
                "/nologo",
                "/fo",
                res_file.to_str().expect("invalid OUT_DIR path"),
                "assets/app.rc",
            ])
            .status()
            .expect("failed to run rc.exe");

        assert!(status.success(), "rc.exe failed to compile assets/app.rc");

        println!("cargo:rustc-link-arg-bins={}", res_file.display());
    }
}
