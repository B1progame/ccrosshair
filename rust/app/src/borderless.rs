//! "Borderless fullscreen" for a game that only runs in a window: the frame is removed and the window
//! sized to its monitor with ordinary window calls, as the user could ask any window. Nothing is
//! injected or read from the game, and the old style and place are kept so it can be put back.

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Seconds the user has to switch to the game.
const SECONDS: u32 = 5;

/// A window that was changed, with everything needed to put it back.
#[derive(Clone)]
pub struct Changed {
    pub id: isize,
    pub title: String,
    pub exe: String,
    pid: u32,
    style: isize,
    ex_style: isize,
    placement: WINDOWPLACEMENT,
}

static CHANGED: Mutex<Vec<Changed>> = Mutex::new(Vec::new());
/// Windows the user put back; a remembered game is not changed again behind their back.
static PUT_BACK: Mutex<Vec<isize>> = Mutex::new(Vec::new());
static COUNTDOWN: AtomicIsize = AtomicIsize::new(0);
static LEFT: AtomicU32 = AtomicU32::new(0);
/// What the countdown window says.
static TEXT: Mutex<String> = Mutex::new(String::new());

pub fn counting() -> bool {
    COUNTDOWN.load(Ordering::Acquire) != 0
}

/// The changed windows that still exist.
pub fn changed() -> Vec<Changed> {
    let mut all = CHANGED.lock().unwrap();
    all.retain(|c| unsafe { owner(c.id as HWND) == c.pid });
    all.clone()
}

unsafe fn owner(hwnd: HWND) -> u32 {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    pid
}

unsafe fn wide_text(hwnd: HWND, read: unsafe extern "system" fn(HWND, *mut u16, i32) -> i32) -> String {
    let mut buf = [0u16; 128];
    let len = read(hwnd, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
    String::from_utf16_lossy(&buf[..len])
}

unsafe fn exe_name(pid: u32) -> String {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(process);
    if ok == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize]).rsplit('\\').next().unwrap_or_default().to_lowercase()
}

/// Why this window must be left alone, if it must. `class` and `exe` describe it.
fn refusal(own: bool, class: &str, exe: &str) -> Option<&'static str> {
    const SHELL_CLASSES: [&str; 4] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];
    const SHELL: [&str; 4] = ["explorer.exe", "searchhost.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe"];
    if own {
        Some("That was ccrosshair itself. Switch to the game before the countdown ends.")
    } else if SHELL_CLASSES.contains(&class) || SHELL.contains(&exe) {
        Some("That was the desktop, the taskbar or another part of Windows. Switch to the game before the countdown ends.")
    } else {
        None
    }
}

unsafe fn monitor_of(hwnd: HWND) -> RECT {
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info);
    info.rcMonitor
}

/// Makes the window in front borderless fullscreen. With `only`, it must belong to that program.
pub fn apply_front(only: Option<&str>) -> Result<String, String> {
    unsafe { apply(GetForegroundWindow(), only) }
}

unsafe fn apply(hwnd: HWND, only: Option<&str>) -> Result<String, String> {
    if hwnd.is_null() || hwnd == GetShellWindow() || hwnd == GetDesktopWindow() || IsWindowVisible(hwnd) == 0 {
        return Err("No window was in front.".into());
    }
    let pid = owner(hwnd);
    let exe = exe_name(pid);
    if only.is_some_and(|name| name != exe || PUT_BACK.lock().unwrap().contains(&(hwnd as isize))) {
        return Err(String::new());
    }
    if let Some(why) = refusal(pid == GetCurrentProcessId(), &wide_text(hwnd, GetClassNameW), &exe) {
        return Err(why.into());
    }
    let title = wide_text(hwnd, GetWindowTextW);
    let name = if title.is_empty() { exe.clone() } else { title };
    if crate::platform::runs_above_us(pid) {
        return Err(format!("{name} runs as administrator. Restart ccrosshair as administrator, then try again."));
    }
    if IsHungAppWindow(hwnd) != 0 {
        return Err(format!("{name} is not responding."));
    }
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let mut placement: WINDOWPLACEMENT = zeroed();
    placement.length = size_of::<WINDOWPLACEMENT>() as u32;
    if GetWindowPlacement(hwnd, &mut placement) == 0 {
        return Err(format!("Windows would not tell where {name} is."));
    }
    let monitor = monitor_of(hwnd);
    let mut now: RECT = zeroed();
    GetWindowRect(hwnd, &mut now);
    let frame = (WS_CAPTION | WS_THICKFRAME) as isize;
    let fills = now.left <= monitor.left && now.top <= monitor.top && now.right >= monitor.right && now.bottom >= monitor.bottom;
    if fills && style & frame != frame && IsZoomed(hwnd) == 0 {
        return Err(format!("{name} already fills the screen."));
    }
    if IsZoomed(hwnd) != 0 || IsIconic(hwnd) != 0 {
        ShowWindow(hwnd, SW_RESTORE);
    }
    let plain = GetWindowLongPtrW(hwnd, GWL_STYLE)
        & !((WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU) as isize);
    let edges = (WS_EX_DLGMODALFRAME | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_STATICEDGE) as isize;
    SetWindowLongPtrW(hwnd, GWL_STYLE, plain);
    if GetWindowLongPtrW(hwnd, GWL_STYLE) & (WS_CAPTION as isize) == WS_CAPTION as isize {
        return Err(format!("{name} does not let its frame be removed."));
    }
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style & !edges);
    place(hwnd, monitor);
    let mut all = CHANGED.lock().unwrap();
    // A second change keeps what was saved the first time.
    if !all.iter().any(|c| c.id == hwnd as isize) {
        all.push(Changed { id: hwnd as isize, title: name.clone(), exe, pid, style, ex_style, placement });
    }
    PUT_BACK.lock().unwrap().retain(|w| *w != hwnd as isize);
    Ok(format!("{name} is now borderless fullscreen."))
}

unsafe fn place(hwnd: HWND, r: RECT) {
    let flags = SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
    SetWindowPos(hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
}

/// Puts one window back exactly as it was.
pub fn restore(id: isize) -> Result<(), String> {
    let saved = {
        let mut all = CHANGED.lock().unwrap();
        let index = all.iter().position(|c| c.id == id).ok_or("That window was already put back.")?;
        all.remove(index)
    };
    let hwnd = saved.id as HWND;
    unsafe {
        if owner(hwnd) != saved.pid {
            return Ok(()); // The game has closed.
        }
        SetWindowLongPtrW(hwnd, GWL_STYLE, saved.style);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, saved.ex_style);
        let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, flags);
        if SetWindowPlacement(hwnd, &saved.placement) == 0 {
            return Err(format!("{} could not be moved back.", saved.title));
        }
    }
    PUT_BACK.lock().unwrap().push(id);
    Ok(())
}

pub fn restore_all() {
    for window in changed() {
        let _ = restore(window.id);
    }
}

/// Ends a running countdown without changing anything.
pub fn cancel() {
    let hwnd = COUNTDOWN.load(Ordering::Acquire);
    if hwnd != 0 {
        unsafe { PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0) };
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Shows the countdown over everything, then changes the window in front. `done` gets the outcome.
pub fn countdown(done: impl FnOnce(String) + Send + 'static) {
    if counting() {
        return;
    }
    std::thread::spawn(move || unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide("CrosshairCountdown");
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(procedure);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        // Fails harmlessly the second time.
        RegisterClassW(&wc);
        LEFT.store(SECONDS, Ordering::Release);
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let hwnd = CreateWindowExW(style, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), instance, null());
        if hwnd.is_null() {
            return done("The countdown could not be shown.".into());
        }
        COUNTDOWN.store(hwnd as isize, Ordering::Release);
        // Esc cancels, from inside the game too.
        RegisterHotKey(hwnd, 1, 0, 0x1B);
        count(hwnd);
        SetTimer(hwnd, 1, 1000, None);
        let mut msg: MSG = zeroed();
        let mut done = Some(done);
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER && msg.wParam == 1 {
                if done.is_none() {
                    DestroyWindow(hwnd);
                } else if LEFT.fetch_sub(1, Ordering::AcqRel) > 1 {
                    count(hwnd);
                } else {
                    UnregisterHotKey(hwnd, 1);
                    let text = apply_front(None).unwrap_or_else(|e| e);
                    say(hwnd, &text);
                    // Report at once; the line on screen only stays a little longer.
                    COUNTDOWN.store(0, Ordering::Release);
                    if let Some(done) = done.take() {
                        done(text);
                    }
                    SetTimer(hwnd, 1, 3000, None);
                }
                continue;
            }
            if msg.message == WM_HOTKEY {
                DestroyWindow(hwnd);
                continue;
            }
            DispatchMessageW(&msg);
        }
        if let Some(done) = done {
            COUNTDOWN.store(0, Ordering::Release);
            done("Cancelled. No window was changed.".into());
        }
    });
}

unsafe fn count(hwnd: HWND) {
    let left = LEFT.load(Ordering::Acquire);
    say(hwnd, &format!("Switch to your game. Borderless fullscreen in {left}. Esc cancels."));
}

/// Shows a line at the top of the screen in use.
unsafe fn say(hwnd: HWND, text: &str) {
    *TEXT.lock().unwrap() = text.to_string();
    let screen = monitor_of(GetForegroundWindow());
    let scale = GetDpiForWindow(hwnd).max(96) as i32;
    let (width, height) = (600 * scale / 96, 64 * scale / 96);
    let x = (screen.left + screen.right - width) / 2;
    let y = screen.top + 48 * scale / 96;
    SetWindowPos(hwnd, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    InvalidateRect(hwnd, null(), 1);
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            let mut area: RECT = zeroed();
            GetClientRect(hwnd, &mut area);
            // The window's dark background and a thin accent line, colors as 0x00BBGGRR.
            let back = CreateSolidBrush(0x000E_0F0C);
            FillRect(dc, &area, back);
            DeleteObject(back);
            let accent = CreateSolidBrush(0x00E2_5049);
            FillRect(dc, &RECT { bottom: area.top + 3, ..area }, accent);
            DeleteObject(accent);
            let scale = GetDpiForWindow(hwnd).max(96) as i32;
            let face = wide("Segoe UI");
            let font = CreateFontW(-15 * scale / 96, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
            let old = SelectObject(dc, font);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00F0_F2EF);
            let text = wide(&TEXT.lock().unwrap());
            let mut inner = RECT { left: area.left + 16, right: area.right - 16, ..area };
            DrawTextW(dc, text.as_ptr(), -1, &mut inner, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            SelectObject(dc, old);
            DeleteObject(font);
            EndPaint(hwnd, &paint);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_the_app_and_windows_alone() {
        assert!(refusal(true, "Tauri Window", "crosshairoverlay.exe").is_some());
        assert!(refusal(false, "Progman", "explorer.exe").is_some());
        assert!(refusal(false, "Shell_TrayWnd", "explorer.exe").is_some());
        assert!(refusal(false, "Windows.UI.Core.CoreWindow", "searchhost.exe").is_some());
        assert!(refusal(false, "GLFW30", "javaw.exe").is_none());
    }
}
