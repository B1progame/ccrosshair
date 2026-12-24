use std::{env, fs, path::PathBuf};

// Without an explicit asInvoker level, Windows asks for elevation because of the file name.
const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
        processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>"#;

fn main() {
    println!("cargo:rerun-if-env-changed=CC_APP_EXE");
    let app = env::var_os("CC_APP_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../target/release/CrosshairOverlay.exe"));
    println!("cargo:rerun-if-changed={}", app.display());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("app.bin");
    fs::copy(&app, &out).unwrap_or_else(|e| panic!("cannot read app exe {}: {e}", app.display()));

    // Files the app needs beside it: DirectML for the zoom, and the C++ runtime a clean PC may lack.
    println!("cargo:rerun-if-env-changed=CC_CRT_DIR");
    let crt = env::var_os("CC_CRT_DIR").map(PathBuf::from).or_else(find_crt).expect(
        "Visual C++ redistributable folder not found; set CC_CRT_DIR",
    );
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for (from, name) in [
        (app.with_file_name("DirectML.dll"), "DirectML.dll"),
        (crt.join("msvcp140.dll"), "msvcp140.dll"),
        (crt.join("msvcp140_1.dll"), "msvcp140_1.dll"),
        (crt.join("vcruntime140.dll"), "vcruntime140.dll"),
        (crt.join("vcruntime140_1.dll"), "vcruntime140_1.dll"),
    ] {
        println!("cargo:rerun-if-changed={}", from.display());
        fs::copy(&from, out_dir.join(name)).unwrap_or_else(|e| panic!("cannot read {}: {e}", from.display()));
    }

    let windows = tauri_build::WindowsAttributes::new()
        .window_icon_path("../app/icons/icon.ico")
        .app_manifest(MANIFEST);
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("tauri build");
}

/// Newest x64 CRT redistributable folder of any installed Visual Studio.
fn find_crt() -> Option<PathBuf> {
    let children = |p: PathBuf| fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let mut found = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        let Some(base) = env::var_os(var) else { continue };
        for year in children(PathBuf::from(base).join("Microsoft Visual Studio")) {
            for edition in children(year) {
                for version in children(edition.join("VC/Redist/MSVC")) {
                    found.extend(children(version.join("x64")).into_iter().filter(|p| {
                        p.join("msvcp140.dll").is_file()
                    }));
                }
            }
        }
    }
    found.sort();
    found.pop()
}
