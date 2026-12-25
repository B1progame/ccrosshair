//! What installing and uninstalling actually do.
use crate::{
    args::Args,
    rules::{self, APP_EXE, INSTALLED_FILES, LICENSE_FILE, RUNTIME_FILES, UNINSTALLER},
    win,
};
use std::{
    env, fs,
    io::Write,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
use winreg::{enums::*, RegKey};

const APP_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app.bin"));
macro_rules! embedded {
    ($name:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $name)) as &[u8]
    };
}
/// Same order as `RUNTIME_FILES`.
const RUNTIME_BYTES: [&[u8]; 5] = [
    embedded!("DirectML.dll"),
    embedded!("msvcp140.dll"),
    embedded!("msvcp140_1.dll"),
    embedded!("vcruntime140.dll"),
    embedded!("vcruntime140_1.dll"),
];
pub const LICENSE: &str = include_str!("../../../LICENSE");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const NAME: &str = "ccrosshair";
/// Shortcut names used before; removed on upgrade and uninstall.
const OLD_NAME: &str = "Crosshair Overlay";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{7A5D8182-0C3B-4F94-A22B-B267C5E33927}_is1";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "CCCrosshairOverlay";

/// Where things go. With CC_INSTALL_SANDBOX everything stays in that folder
/// and the registry is neither read nor written.
pub struct Env {
    pub sandbox: Option<PathBuf>,
    default_dir: PathBuf,
    menu: PathBuf,
    desktop: PathBuf,
    log_file: Option<PathBuf>,
}

pub struct Options {
    pub dir: String,
    pub desktop: bool,
    /// None leaves the current setting alone.
    pub autostart: Option<bool>,
}

impl Env {
    pub fn detect(args: &Args) -> Result<Env, String> {
        let log_file = args.log.as_ref().map(PathBuf::from);
        let sandbox = env::var_os("CC_INSTALL_SANDBOX").filter(|v| !v.is_empty()).map(PathBuf::from);
        if let Some(root) = sandbox {
            let root = std::path::absolute(root).map_err(|e| e.to_string())?;
            return Ok(Env {
                default_dir: root.join("app"),
                menu: root.join("StartMenu").join(NAME),
                desktop: root.join("Desktop"),
                sandbox: Some(root),
                log_file,
            });
        }
        let missing = || "Windows did not report a user folder.".to_string();
        let local = win::local_app_data().ok_or_else(missing)?;
        Ok(Env {
            default_dir: local.join("Programs").join(NAME),
            menu: win::programs_menu().ok_or_else(missing)?.join(NAME),
            desktop: win::desktop().ok_or_else(missing)?,
            sandbox: None,
            log_file,
        })
    }

    pub fn log(&self, line: &str) {
        if let Some(path) = &self.log_file {
            if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = writeln!(file, "{line}");
            }
        }
    }

    /// The folder of an existing install, otherwise the standard one.
    pub fn suggested_dir(&self) -> PathBuf {
        self.registered_dir()
            .filter(|d| d.join(APP_EXE).is_file() && self.check_dir(&d.to_string_lossy()).is_ok())
            .unwrap_or_else(|| self.default_dir.clone())
    }

    fn registered_dir(&self) -> Option<PathBuf> {
        if self.sandbox.is_some() {
            return None;
        }
        let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(UNINSTALL_KEY).ok()?;
        let value: String = key.get_value("InstallLocation").ok()?;
        Some(PathBuf::from(value.trim_end_matches('\\')))
    }

    pub fn check_dir(&self, raw: &str) -> Result<PathBuf, String> {
        let var = |n: &str| env::var_os(n).map(PathBuf::from);
        let mut exact: Vec<PathBuf> = ["USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "OneDrive", "ProgramData", "ProgramFiles", "ProgramFiles(x86)", "PUBLIC"]
            .iter()
            .filter_map(|n| var(n))
            .collect();
        if let Some(local) = var("LOCALAPPDATA") {
            exact.push(local.join("Programs"));
        }
        exact.extend([win::desktop(), win::programs_menu()].into_iter().flatten());
        let trees: Vec<PathBuf> = var("SystemRoot").into_iter().collect();
        let dir = rules::validate_dir(raw, &exact, &trees)?;
        match &self.sandbox {
            Some(root) if !rules::is_within(&dir, root) => Err("Sandbox mode: the folder must be inside the sandbox.".into()),
            _ => Ok(dir),
        }
    }

    /// Removes shortcuts made under the old name, only where they point into `dir`.
    fn remove_old_shortcuts(&self, dir: &Path) {
        let Some(programs) = self.menu.parent() else { return };
        let menu = programs.join(OLD_NAME);
        remove_shortcut(&menu.join(format!("{OLD_NAME}.lnk")), dir);
        remove_shortcut(&menu.join(format!("Uninstall {OLD_NAME}.lnk")), dir);
        remove_shortcut(&self.desktop.join(format!("{OLD_NAME}.lnk")), dir);
        // Only succeeds when nothing else is left in it.
        let _ = std::fs::remove_dir(menu);
    }

    pub fn has_desktop_shortcut(&self) -> bool {
        [NAME, OLD_NAME].iter().any(|n| self.desktop.join(format!("{n}.lnk")).is_file())
    }

    pub fn has_autostart(&self) -> bool {
        self.sandbox.is_none()
            && RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(RUN_KEY)
                .and_then(|k| k.get_value::<String, _>(RUN_VALUE))
                .is_ok()
    }

    pub fn install(&self, options: &Options, step: &mut dyn FnMut(u8, &str)) -> Result<PathBuf, String> {
        let dir = self.check_dir(&options.dir)?;
        self.log(&format!("install {VERSION} into {}", dir.display()));
        let exe = dir.join(APP_EXE);

        step(8, "Preparing the folder");
        fs::create_dir_all(&dir).map_err(|e| format!("Cannot create the folder: {e}"))?;

        step(22, "Closing the running app");
        let closed = win::close_processes(&exe)?;
        self.log(&format!("closed {closed} running instance(s)"));
        let legacy = rules::has_legacy_layout(&dir);

        step(40, "Copying ccrosshair");
        write_atomic(&exe, APP_BYTES)?;
        for (name, bytes) in RUNTIME_FILES.iter().zip(RUNTIME_BYTES) {
            write_atomic(&dir.join(name), bytes)?;
        }
        // The bundled upscaling model is Apache-2.0, which requires its licence to travel with it.
        let notices = [
            LICENSE,
            include_str!("../../crates/zoom/assets/MODEL_NOTICE.md"),
            include_str!("../../crates/zoom/assets/LICENSE-Apache-2.0.txt"),
        ]
        .join("\n\n");
        write_atomic(&dir.join(LICENSE_FILE), notices.as_bytes())?;
        let me = env::current_exe().map_err(|e| e.to_string())?;
        let uninstaller = dir.join(UNINSTALLER);
        if !rules::same_path(&me, &uninstaller) {
            let bytes = fs::read(&me).map_err(|e| format!("Cannot read the installer: {e}"))?;
            write_atomic(&uninstaller, &bytes)?;
        }

        if legacy {
            step(62, "Removing files of version 1");
            rules::remove_legacy(&dir, &mut |line| self.log(line));
        }

        step(74, "Creating shortcuts");
        fs::create_dir_all(&self.menu).map_err(|e| format!("Cannot create the Start menu folder: {e}"))?;
        self.remove_old_shortcuts(&dir);
        win::create_shortcut(&self.menu.join(format!("{NAME}.lnk")), &exe, "")?;
        win::create_shortcut(&self.menu.join(format!("Uninstall {NAME}.lnk")), &uninstaller, "--uninstall")?;
        let desktop_link = self.desktop.join(format!("{NAME}.lnk"));
        if options.desktop {
            fs::create_dir_all(&self.desktop).map_err(|e| e.to_string())?;
            win::create_shortcut(&desktop_link, &exe, "")?;
        } else {
            remove_shortcut(&desktop_link, &dir);
        }

        step(90, "Registering with Windows");
        self.register(&dir, options.autostart)?;
        step(100, "Finished");
        self.log("install succeeded");
        Ok(dir)
    }

    fn register(&self, dir: &Path, autostart: Option<bool>) -> Result<(), String> {
        let exe = dir.join(APP_EXE).display().to_string();
        let uninstall = format!("\"{}\" --uninstall", dir.join(UNINSTALLER).display());
        let run = format!("\"{exe}\" --tray-start");
        if let Some(root) = &self.sandbox {
            let note = format!("skipped registry\nUninstallString={uninstall}\nautostart={autostart:?} {run}\n");
            return fs::write(root.join("registry.txt"), note).map_err(|e| e.to_string());
        }
        let write = || -> std::io::Result<()> {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let (key, _) = hkcu.create_subkey(UNINSTALL_KEY)?;
            key.set_value("DisplayName", &NAME)?;
            key.set_value("DisplayVersion", &VERSION)?;
            key.set_value("Publisher", &"B1progame")?;
            key.set_value("URLInfoAbout", &"https://github.com/B1progame/ccrosshair")?;
            key.set_value("DisplayIcon", &exe)?;
            key.set_value("InstallLocation", &format!("{}\\", dir.display()))?;
            key.set_value("UninstallString", &uninstall)?;
            key.set_value("QuietUninstallString", &format!("{uninstall} /SILENT"))?;
            let size = (APP_BYTES.len() as u64 * 2 / 1024) as u32;
            key.set_value("EstimatedSize", &size)?;
            key.set_value("NoModify", &1u32)?;
            key.set_value("NoRepair", &1u32)?;
            match autostart {
                Some(true) => hkcu.create_subkey(RUN_KEY)?.0.set_value(RUN_VALUE, &run)?,
                Some(false) => {
                    if let Ok(k) = hkcu.open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE) {
                        let _ = k.delete_value(RUN_VALUE);
                    }
                }
                None => {}
            }
            Ok(())
        };
        write().map_err(|e| format!("Cannot write the registry: {e}"))
    }

    /// The folder this uninstaller is responsible for: the one it sits in.
    pub fn uninstall_dir(&self) -> Result<PathBuf, String> {
        let me = env::current_exe().map_err(|e| e.to_string())?;
        let dir = me.parent().ok_or("Unknown location.")?;
        let named = me.file_name().is_some_and(|n| n.eq_ignore_ascii_case(UNINSTALLER));
        if !named || !dir.join(APP_EXE).is_file() {
            return Err("Run uninstall.exe from the folder ccrosshair is installed in.".into());
        }
        self.check_dir(&dir.to_string_lossy())
    }

    /// Removes only what `install` created. Settings in %APPDATA% are never touched.
    /// Call `finish_uninstall` right before the process exits.
    pub fn uninstall(&self, step: &mut dyn FnMut(u8, &str)) -> Result<(), String> {
        let dir = self.uninstall_dir()?;
        self.log(&format!("uninstall from {}", dir.display()));
        step(15, "Closing the running app");
        win::close_processes(&dir.join(APP_EXE))?;

        step(45, "Removing files");
        for name in INSTALLED_FILES {
            match fs::remove_file(dir.join(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("Cannot remove {name}: {e}"))
                }
                _ => {}
            }
        }

        step(70, "Removing shortcuts");
        self.remove_old_shortcuts(&dir);
        remove_shortcut(&self.menu.join(format!("{NAME}.lnk")), &dir);
        remove_shortcut(&self.menu.join(format!("Uninstall {NAME}.lnk")), &dir);
        remove_shortcut(&self.desktop.join(format!("{NAME}.lnk")), &dir);
        let _ = fs::remove_dir(&self.menu);

        step(88, "Cleaning up Windows entries");
        if self.sandbox.is_none() {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            if self.registered_dir().is_some_and(|d| rules::same_path(&d, &dir)) {
                let _ = hkcu.delete_subkey_all(UNINSTALL_KEY);
            }
            if let Ok(k) = hkcu.open_subkey_with_flags(RUN_KEY, KEY_QUERY_VALUE | KEY_SET_VALUE) {
                let exe = dir.join(APP_EXE).display().to_string().to_lowercase();
                if k.get_value::<String, _>(RUN_VALUE).is_ok_and(|v| v.to_lowercase().contains(&exe)) {
                    let _ = k.delete_value(RUN_VALUE);
                }
            }
        }
        step(100, "Removed");
        Ok(())
    }

    /// A running exe cannot delete itself, so a hidden shell does it a moment later.
    /// `rmdir` without /s only removes an empty folder.
    pub fn finish_uninstall(&self, dir: &Path) {
        const NO_WINDOW: u32 = 0x0800_0000;
        let file = dir.join(UNINSTALLER);
        let system = PathBuf::from(env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32");
        let script = format!(
            "/d /s /c \"\"{ping}\" -n 3 127.0.0.1 >nul & del /f /q \"{file}\" & rmdir \"{dir}\"\"",
            ping = system.join("ping.exe").display(),
            file = file.display(),
            dir = dir.display(),
        );
        let result = Command::new(system.join("cmd.exe"))
            .raw_arg(script)
            .current_dir(env::temp_dir())
            .creation_flags(NO_WINDOW)
            .spawn();
        if let Err(e) = result {
            self.log(&format!("could not schedule removal of the uninstaller: {e}"));
        }
    }

    pub fn launch(&self, dir: &Path) {
        if self.sandbox.is_some() {
            self.log("sandbox mode: not launching the app");
        } else if let Err(e) = Command::new(dir.join(APP_EXE)).current_dir(dir).spawn() {
            self.log(&format!("could not launch: {e}"));
        }
    }
}

/// Deletes a shortcut only if it points into `dir`.
fn remove_shortcut(link: &Path, dir: &Path) {
    if win::shortcut_target(link).is_some_and(|t| rules::is_within(&t, dir)) {
        let _ = fs::remove_file(link);
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(format!(".new-{}", std::process::id()));
    let temp = PathBuf::from(temp);
    let fail = |e: std::io::Error| format!("Cannot write {}: {e}", path.display());
    let written = fs::File::create(&temp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    // A just-closed process or a virus scanner can hold the target for a moment.
    let mut result = written;
    if result.is_ok() {
        for attempt in 0..20 {
            result = fs::rename(&temp, path);
            if result.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100 + attempt * 10));
        }
    }
    result.map_err(|e| {
        let _ = fs::remove_file(&temp);
        fail(e)
    })
}
