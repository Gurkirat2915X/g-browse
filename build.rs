use std::env;
use std::path::PathBuf;
use std::process::Command;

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
    }
}
