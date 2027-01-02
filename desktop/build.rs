use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=icons/rbc.ico");
    println!("cargo:rerun-if-changed=icons/app.rc");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("app.res");
    let sdk = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join("Windows Kits/10/bin");
    let rc = fs::read_dir(sdk)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|dir| dir.path().join("x64/rc.exe"))
        .filter(|file| file.is_file())
        .max()
        .unwrap_or_else(|| "rc.exe".into());
    let status = Command::new(rc)
        .args(["/nologo", "/fo"])
        .arg(&output)
        .arg("icons/app.rc")
        .status()
        .expect("Install the Windows SDK resource compiler (rc.exe)");
    assert!(status.success(), "Failed to compile the RBC Macro icon");
    println!("cargo:rustc-link-arg-bin=rbc-macro={}", output.display());
}
