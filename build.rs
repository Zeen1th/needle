use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/needle.rc");
    println!("cargo:rerun-if-changed=assets/needle.ico");
    println!("cargo:rerun-if-changed=assets/sites");
    // Launching Needle or searching the built-in sites doesn't need WinHTTP.
    println!("cargo:rustc-link-arg-bin=needle-desktop=/DELAYLOAD:winhttp.dll");
    println!("cargo:rustc-link-arg-bin=needle-desktop=delayimp.lib");
    println!("cargo:rerun-if-env-changed=WindowsSdkDir");
    let sdk = env::var_os("WindowsSdkDir")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("ProgramFiles(x86)").expect("Windows SDK required"))
                .join(r"Windows Kits\10")
        });
    let mut kits: Vec<_> = fs::read_dir(sdk.join("bin"))
        .expect("Install the Windows 10 or 11 SDK")
        .flatten()
        .filter(|d| d.path().join(r"x64\rc.exe").is_file())
        .collect();
    kits.sort_by_key(|d| {
        d.file_name()
            .to_string_lossy()
            .split('.')
            .map(|s| s.parse::<u32>().unwrap_or(0))
            .collect::<Vec<_>>()
    });
    let kit = kits
        .last()
        .expect("Windows SDK resource compiler not found");
    let includes = sdk.join("Include").join(kit.file_name());
    let res = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("needle.res");
    let status = Command::new(kit.path().join(r"x64\rc.exe"))
        .arg("/nologo")
        .arg("/i")
        .arg(includes.join("um"))
        .arg("/i")
        .arg(includes.join("shared"))
        .arg("/fo")
        .arg(&res)
        .arg("assets/needle.rc")
        .status()
        .expect("Run rc.exe");
    assert!(status.success(), "Failed to compile Needle resources");
    println!("cargo:rustc-link-arg-bin=needle-desktop={}", res.display());
    println!(
        "cargo:rustc-link-arg-bin=needle-desktop=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );
}
