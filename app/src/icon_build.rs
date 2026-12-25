// Include the icon in the executable so pinned shortcuts have it even before launch.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    use std::{env, fs, path::PathBuf, process::Command};
    println!("cargo:rerun-if-changed=src/icons/grapevine-v2.ico");
    println!("cargo:rerun-if-env-changed=RC");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let script = dir.join("icon.rc");
    let resource = dir.join("icon.res");
    fs::write(&script, "1 ICON \"src/icons/grapevine-v2.ico\"\n").unwrap();

    // A normal Windows shell may not have the SDK tools on PATH.
    let compiler = env::var_os("RC").map(PathBuf::from).or_else(|| {
        let sdk = PathBuf::from(env::var_os("ProgramFiles(x86)")?).join("Windows Kits/10/bin");
        fs::read_dir(sdk).ok()?.flatten().map(|v| v.path().join("x64/rc.exe"))
            .filter(|p| p.is_file()).max()
    }).unwrap_or_else(|| "rc.exe".into());
    let status = Command::new(compiler).args(["/nologo", "/fo"]).arg(&resource).arg(script)
        .status().expect("Install Windows SDK or set RC to the resource compiler path");
    assert!(status.success(), "Windows icon resource compilation failed");
    println!("cargo:rustc-link-arg-bin=grapevine={}", resource.display());
}
