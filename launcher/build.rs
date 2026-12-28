#[path = "src/integrity.rs"]
mod integrity;

fn main() {
    use std::{env, fs, path::PathBuf, process::Command};
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // Launcher and core are built in the same target directory.
    let core = out
        .ancestors()
        .find(|p| p.file_name().is_some_and(|s| s == "build"))
        .and_then(|p| p.parent())
        .expect("Cargo build directory")
        .join("norr_core.dll");
    println!("cargo:rerun-if-changed={}", core.display());
    println!("cargo:rerun-if-changed=src/integrity.rs");
    let mut input = fs::File::open(&core).expect("build the release core before the launcher");
    let digest = integrity::digest(&mut input).expect("cannot pin the core");
    fs::write(out.join("core.sha256"), digest).expect("write launcher's version pin");
    for resource in ["norr.ico", "norr.rc", "app.manifest"] {
        println!("cargo:rerun-if-changed=../assets/{resource}");
    }
    let res = out.join("norr.res");
    let ok = Command::new("rc.exe")
        .current_dir("..")
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg("assets/norr.rc")
        .status()
        .expect("Windows resource compiler");
    assert!(ok.success());
    println!("cargo:rustc-link-arg={}", res.display());
}
