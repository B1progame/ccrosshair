//! The few things that differ between operating systems, outside the overlay itself.

use cc_core::api::Platform;
#[cfg(not(windows))]
use std::path::Path;

/// What works here. Linux depends on the session, so this is decided at runtime.
#[cfg(windows)]
pub fn detect() -> Platform {
    Platform::default()
}

#[cfg(target_os = "macos")]
pub fn detect() -> Platform {
    Platform {
        os: "macos".into(),
        monitor_offsets: false,
        fullscreen_only: false,
        gray_on_bright: false,
        zoom: false,
        update: false,
        notes: vec!["Games running in exclusive full screen may cover the crosshair; use windowed or borderless.".into()],
        ..Platform::default()
    }
}

#[cfg(target_os = "linux")]
pub fn detect() -> Platform {
    let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    let display = set("DISPLAY");
    let wayland = set("WAYLAND_DISPLAY") || std::env::var_os("XDG_SESSION_TYPE").is_some_and(|v| v == "wayland");
    let flatpak = Path::new("/.flatpak-info").exists();
    let mut notes = Vec::new();
    if !display {
        notes.push("No X11 or XWayland display was found, so the crosshair cannot be shown.".into());
    } else if wayland {
        notes.push(
            "Wayland: the crosshair works over X11 and Proton games (XWayland). Hotkeys and mouse aiming \
             only react while such a window has focus, and native Wayland windows may cover the crosshair."
                .into(),
        );
    }
    Platform {
        os: "linux".into(),
        overlay: display,
        hotkeys: display,
        mouse: display,
        zoom: false,
        update: false,
        startup: !flatpak,
        game_scan: !flatpak,
        game_profiles: display && !flatpak,
        monitor_offsets: false,
        fullscreen_only: false,
        gray_on_bright: false,
        notes,
    }
}

/// Every monitor as (handle, area, main), the main one first: the order 1.x numbers them in.
#[cfg(windows)]
pub fn monitors() -> Vec<(isize, windows_sys::Win32::Foundation::RECT, bool)> {
    use windows_sys::Win32::Foundation::{LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> i32 {
        let list = &mut *(list as *mut Vec<(isize, RECT, bool)>);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            // 1 is MONITORINFOF_PRIMARY.
            list.push((monitor as isize, info.rcMonitor, info.dwFlags & 1 != 0));
        }
        1
    }
    let mut list: Vec<(isize, RECT, bool)> = Vec::new();
    unsafe {
        EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(add), &mut list as *mut _ as LPARAM);
    }
    list.sort_by_key(|m| !m.2);
    list
}

#[cfg(windows)]
pub fn screens() -> Vec<cc_core::api::Screen> {
    monitors()
        .iter()
        .enumerate()
        .map(|(i, (_, r, primary))| cc_core::api::Screen {
            id: format!("screen:{i}"),
            width: r.right - r.left,
            height: r.bottom - r.top,
            primary: *primary,
        })
        .collect()
}

#[cfg(not(windows))]
pub fn screens() -> Vec<cc_core::api::Screen> {
    Vec::new()
}

/// Left, top, right, bottom of the screen called `screen:<number>`, if it is there.
pub fn screen_area(id: &str) -> Option<[i32; 4]> {
    let number: usize = id.strip_prefix("screen:")?.parse().ok()?;
    #[cfg(windows)]
    return monitors().get(number).map(|(_, r, _)| [r.left, r.top, r.right, r.bottom]);
    #[cfg(not(windows))]
    {
        let _ = number;
        None
    }
}

#[cfg(windows)]
pub fn probe_displays() -> Vec<cc_core::api::DisplayProbe> {
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    monitors()
        .into_iter()
        .map(|(monitor, r, primary)| {
            let (mut dpi_x, mut dpi_y) = (96, 96);
            let capture_ok = unsafe {
                GetDpiForMonitor(monitor as HMONITOR, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
                let screen = GetDC(std::ptr::null_mut());
                let memory = CreateCompatibleDC(screen);
                let bitmap = CreateCompatibleBitmap(screen, 2, 2);
                let old = SelectObject(memory, bitmap);
                let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                let copied = !bitmap.is_null() && BitBlt(memory, 0, 0, 2, 2, screen, x, y, SRCCOPY) != 0;
                SelectObject(memory, old);
                DeleteObject(bitmap);
                DeleteDC(memory);
                ReleaseDC(std::ptr::null_mut(), screen);
                copied
            };
            cc_core::api::DisplayProbe {
                x: r.left,
                y: r.top,
                width: r.right - r.left,
                height: r.bottom - r.top,
                primary,
                scale_percent: dpi_x * 100 / 96,
                capture_ok,
                status: if capture_ok { "A test picture could be taken." } else { "No test picture could be taken." }.into(),
            }
        })
        .collect()
}

#[cfg(not(windows))]
pub fn probe_displays() -> Vec<cc_core::api::DisplayProbe> {
    Vec::new()
}

#[cfg(windows)]
pub fn set_startup(on: bool) -> Result<(), String> {
    use windows_sys::Win32::System::Registry::*;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = wide("CCCrosshairOverlay");
    let code = unsafe {
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let value = wide(&format!("\"{}\" --tray-start", exe.display()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        } else {
            match RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) {
                2 => 0, // Already absent.
                code => code,
            }
        }
    };
    if code == 0 { Ok(()) } else { Err(format!("Windows refused the startup change ({code})")) }
}

/// Writes or removes the file that starts the app at login.
#[cfg(not(windows))]
fn login_file(path: &Path, contents: Option<String>) -> Result<(), String> {
    let result = match contents {
        Some(text) => path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, text)),
        None => match std::fs::remove_file(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        },
    };
    result.map_err(|e| format!("The startup change failed: {e}"))
}

#[cfg(target_os = "linux")]
pub fn set_startup(on: bool) -> Result<(), String> {
    use std::path::PathBuf;
    if !detect().startup {
        return if on { Err("Starting with the system is not available in the Flatpak version.".into()) } else { Ok(()) };
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or("No home folder")?;
    let contents = if on {
        // An AppImage runs from a temporary mount; the image itself is what must be started.
        let exe = match std::env::var_os("APPIMAGE") {
            Some(path) => PathBuf::from(path),
            None => std::env::current_exe().map_err(|e| e.to_string())?,
        };
        let mut quoted = String::new();
        for c in exe.to_string_lossy().chars() {
            match c {
                '"' | '`' | '$' => quoted.extend(['\\', '\\', c]),
                '\\' => quoted.push_str("\\\\\\\\"),
                '%' => quoted.push_str("%%"),
                _ => quoted.push(c),
            }
        }
        Some(format!(
            "[Desktop Entry]\nType=Application\nName=ccrosshair\nExec=\"{quoted}\" --tray-start\nTerminal=false\n"
        ))
    } else {
        None
    };
    login_file(&config.join("autostart/io.github.b1progame.CrosshairOverlay.desktop"), contents)
}

#[cfg(target_os = "macos")]
pub fn set_startup(on: bool) -> Result<(), String> {
    let home = std::env::var_os("HOME").ok_or("No home folder")?;
    let path = Path::new(&home).join("Library/LaunchAgents/io.github.b1progame.ccrosshair.plist");
    let contents = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = exe.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        Some(format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n\
             <key>Label</key><string>io.github.b1progame.ccrosshair</string>\n\
             <key>ProgramArguments</key><array><string>{exe}</string><string>--tray-start</string></array>\n\
             <key>RunAtLoad</key><true/>\n</dict>\n</plist>\n"
        ))
    } else {
        None
    };
    login_file(&path, contents)
}

pub fn open_folder(path: &str) -> Result<(), String> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(path).spawn().map(drop).map_err(|e| e.to_string())
}
