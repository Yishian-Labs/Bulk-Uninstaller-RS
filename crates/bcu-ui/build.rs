use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=bcu-ui.manifest");
    println!("cargo:rerun-if-changed=bcu-ui.rc");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("PROFILE").as_deref() != Ok("release") {
        return;
    }

    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if env == "msvc" {
        println!("cargo:rustc-link-arg-bin=bcu-ui=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bin=bcu-ui=/MANIFESTUAC:level='requireAdministrator'");
        return;
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let res_obj = out_dir.join("bcu-ui-manifest.o");
    let windres = ["x86_64-w64-mingw32-windres", "windres"]
        .into_iter()
        .find(|bin| {
            Command::new(bin)
                .arg("--version")
                .output()
                .is_ok_and(|o| o.status.success())
        });

    if let Some(tool) = windres {
        let status = Command::new(tool)
            .args(["-i", "bcu-ui.rc", "-O", "coff", "-o"])
            .arg(&res_obj)
            .status()
            .expect("invoke windres");
        if status.success() {
            println!("cargo:rustc-link-arg-bin=bcu-ui={}", res_obj.display());
        } else {
            panic!("windres failed with status {status}");
        }
    }
}
