#[path = "filters/compile.rs"]
mod filters;

fn main() {
    let ui = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/browser.slint", ui).expect("Compile Norr's interface");
    println!("cargo:rerun-if-changed=filters/compile.rs");
    println!("cargo:rerun-if-changed=assets/norr.ico");
    println!("cargo:rerun-if-changed=assets/norr.rc");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("norr.res");
    let rc = std::process::Command::new("rc.exe")
        .args(["/nologo", "/fo"])
        .arg(&output)
        .arg("assets/norr.rc")
        .status()
        .expect("Run Cargo in a Visual Studio Developer shell with the Windows SDK");
    assert!(rc.success(), "Windows resource compiler");
    println!("cargo:rustc-link-arg={}", output.display());
    filters::compile();
}
