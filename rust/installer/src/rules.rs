//! Path validation and the rules deciding what may be deleted.
use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};

pub const APP_EXE: &str = "CrosshairOverlay.exe";
pub const LICENSE_FILE: &str = "LICENSE.txt";
pub const UNINSTALLER: &str = "uninstall.exe";
/// Every file this installer puts into the install folder.
pub const RUNTIME_FILES: [&str; 5] = [
    "DirectML.dll",
    "msvcp140.dll",
    "msvcp140_1.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
];
pub const INSTALLED_FILES: [&str; 7] = [
    APP_EXE,
    LICENSE_FILE,
    RUNTIME_FILES[0],
    RUNTIME_FILES[1],
    RUNTIME_FILES[2],
    RUNTIME_FILES[3],
    RUNTIME_FILES[4],
];

const REPARSE_POINT: u32 = 0x400;

fn fold(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    fold(a) == fold(b)
}

/// True when `path` is `root` or lies below it.
pub fn is_within(path: &Path, root: &Path) -> bool {
    let (p, r) = (fold(path), fold(root));
    p == r || p.starts_with(&format!("{r}\\"))
}

/// Accepts only a plain folder on a lettered drive. `exact` folders may not be
/// used themselves (their subfolders may), `trees` may not be used at all.
pub fn validate_dir(raw: &str, exact: &[PathBuf], trees: &[PathBuf]) -> Result<PathBuf, String> {
    let text = raw.trim().replace('/', "\\");
    let text = text.trim_end_matches('\\');
    let bytes = text.as_bytes();
    if bytes.len() < 4 || !bytes[0].is_ascii_alphabetic() || &bytes[1..3] != b":\\" {
        return Err("Choose a folder such as C:\\Apps\\Crosshair Overlay.".into());
    }
    if text.len() > 200 {
        return Err("The folder path is too long.".into());
    }
    for part in text[3..].split('\\') {
        let bad_char = part.chars().any(|c| c.is_control() || "<>:\"|?*%".contains(c));
        // Trailing dots and spaces are silently dropped by Windows; this also covers "." and "..".
        if part.is_empty() || bad_char || part.ends_with('.') || part.ends_with(' ') {
            return Err("The folder path contains a name that Windows does not allow.".into());
        }
    }
    let path = PathBuf::from(text);
    if exact.iter().any(|p| same_path(&path, p)) || trees.iter().any(|p| is_within(&path, p)) {
        return Err("Choose a folder of its own, not a system or profile folder.".into());
    }
    Ok(path)
}

fn is_link(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & REPARSE_POINT != 0
}

/// True when `dir` holds a 1.x (PyInstaller) install. Must be asked before the new exe is written.
pub fn has_legacy_layout(dir: &Path) -> bool {
    let internal = fs::symlink_metadata(dir.join("_internal"));
    dir.join(APP_EXE).is_file() && internal.is_ok_and(|m| m.is_dir() && !is_link(&m))
}

/// Removes exactly the 1.x leftovers. Call only when `has_legacy_layout` was true.
pub fn remove_legacy(dir: &Path, log: &mut dyn FnMut(&str)) {
    match fs::remove_dir_all(dir.join("_internal")) {
        Ok(()) => log("removed 1.x folder _internal"),
        Err(e) => log(&format!("could not fully remove _internal: {e}")),
    }
    for name in ["unins000.exe", "unins000.dat"] {
        if fs::remove_file(dir.join(name)).is_ok() {
            log(&format!("removed 1.x file {name}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ccdeploy-test-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn dir_validation() {
        let exact = [PathBuf::from(r"C:\Users\me")];
        let trees = [PathBuf::from(r"C:\Windows")];
        let ok = |s: &str| validate_dir(s, &exact, &trees).is_ok();
        assert!(ok(r"C:\Users\me\AppData\Local\Programs\Crosshair Overlay\"));
        assert!(ok("D:/Games/CC"));
        for bad in [
            "", r"C:\", "Programs", r"\\server\share\x", r"\\?\C:\x", r"C:\a\..\b", r"C:\a.\b",
            r"C:\a\ \b", r"C:\a|b", r"C:\%TEMP%", r"c:\users\ME", r"C:\Windows\System32",
            r"C:\x:stream", r"C:\a\\b",
        ] {
            assert!(!ok(bad), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn legacy_cleanup_is_narrow() {
        let dir = temp("legacy");
        fs::create_dir_all(dir.join("_internal").join("deep")).unwrap();
        for f in ["unins000.exe", "unins000.dat", "unins001.exe", "keep.txt"] {
            fs::write(dir.join(f), "x").unwrap();
        }
        assert!(!has_legacy_layout(&dir), "without the app exe nothing is legacy");
        fs::write(dir.join(APP_EXE), "old").unwrap();
        assert!(has_legacy_layout(&dir));
        remove_legacy(&dir, &mut |_| {});
        assert!(!dir.join("_internal").exists() && !dir.join("unins000.exe").exists());
        assert!(!dir.join("unins000.dat").exists());
        for f in [APP_EXE, "unins001.exe", "keep.txt"] {
            assert!(dir.join(f).exists(), "{f} must stay");
        }
        assert!(!has_legacy_layout(&dir));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn containment() {
        assert!(is_within(Path::new(r"C:\A\b\c.exe"), Path::new(r"c:\a\B")));
        assert!(!is_within(Path::new(r"C:\a\bc"), Path::new(r"C:\a\b")));
    }
}
