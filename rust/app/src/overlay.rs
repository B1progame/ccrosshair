//! The crosshair itself: a click-through window drawn by a per-system backend. It redraws only when
//! something changes and reacts to events (mouse, hotkeys, foreground window) where the system allows.

use cc_core::{raster, settings::AdsMode, Style};
use std::sync::{Arc, Mutex};

/// What should currently be on screen.
#[derive(Clone, Default)]
pub struct Scene {
    pub visible: bool,
    pub style: Style,
    pub ads_on: bool,
    pub ads_mode: AdsMode,
    /// `None` hides the crosshair while aiming.
    pub ads_style: Option<Style>,
    pub offset: (i32, i32),
    pub hotkeys: [String; 4],
    /// Spread percentage and milliseconds for the left-button fire pulse.
    pub pulse: Option<(i32, u32)>,
    /// Activation key of the magnifier and whether it toggles. `None` means the keyboard is not watched.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub zoom_key: Option<(String, bool)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Event {
    ToggleOverlay,
    NextStyle,
    PreviousStyle,
    NextFavorite,
    /// Another program already owns this hotkey.
    HotkeyTaken,
    ZoomOn,
    ZoomOff,
    /// Foreground window changed; carries its executable name in lower case.
    Foreground,
    /// The overlay cannot run here; carries the reason.
    #[cfg_attr(windows, allow(dead_code))]
    Unavailable,
}

pub type Handler = Box<dyn Fn(Event, &str) + Send>;

/// Next latch and aiming state for one right-button transition.
pub fn next_ads(mode: AdsMode, down: bool, was_down: bool, latched: bool) -> (bool, bool) {
    match mode {
        AdsMode::Toggle => {
            let next = if down && !was_down { !latched } else { latched };
            (next, next)
        }
        AdsMode::Hold => (false, down),
    }
}

#[derive(Clone)]
pub struct Overlay {
    scene: Arc<Mutex<Scene>>,
    handle: backend::Handle,
}

impl Overlay {
    pub fn set(&self, scene: Scene) {
        *self.scene.lock().unwrap() = scene;
        backend::poke(&self.handle);
    }

    pub fn start(handler: Handler) -> Self {
        let overlay = Self { scene: Arc::default(), handle: Default::default() };
        backend::start(overlay.clone(), handler);
        overlay
    }
}

/// Turns "CTRL+ALT+UP" into Windows modifier bits and a virtual key code.
pub fn parse_hotkey(text: &str) -> Option<(u32, u32)> {
    let mut mods = 0;
    let mut key = None;
    for part in text.split('+').map(|p| p.trim().to_ascii_uppercase()) {
        match part.as_str() {
            "ALT" => mods |= 1,
            "CTRL" | "CONTROL" => mods |= 2,
            "SHIFT" => mods |= 4,
            "META" | "WIN" => mods |= 8,
            "LEFT" => key = Some(0x25),
            "UP" => key = Some(0x26),
            "RIGHT" => key = Some(0x27),
            "DOWN" => key = Some(0x28),
            "HOME" => key = Some(0x24),
            "END" => key = Some(0x23),
            "SPACE" => key = Some(0x20),
            p if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => key = Some(p.as_bytes()[0] as u32),
            p => {
                let n: u32 = p.strip_prefix('F')?.parse().ok()?;
                key = (1..=24).contains(&n).then(|| 0x6F + n);
            }
        }
    }
    key.map(|k| (mods, k))
}

/// Spreads the arms for one shot.
fn pulsed(style: &Style, percent: i32) -> Style {
    let extra = (((style.gap + style.arm_length) * percent) as f32 / 100.0).round().max(1.0) as i32;
    Style {
        gap: style.gap + extra,
        circle_radius: style.circle_radius + extra / 2,
        ..style.clone()
    }
}

/// Size and premultiplied BGRA pixels of what should be on screen, if anything.
fn frame(scene: &Scene, aiming: bool, pulsing: bool, ms: u64) -> Option<(u32, Vec<u8>)> {
    if !scene.visible {
        return None;
    }
    let style = if scene.ads_on && aiming { scene.ads_style.as_ref()? } else { &scene.style };
    let style = style.frame_at(ms);
    match scene.pulse {
        Some((percent, _)) if pulsing => Some(raster::render_bgra(&pulsed(&style, percent))),
        _ => Some(raster::render_bgra(&style)),
    }
}

#[cfg(target_os = "linux")]
#[path = "overlay_x11.rs"]
mod backend;

#[cfg(target_os = "macos")]
#[path = "overlay_mac.rs"]
mod backend;

#[cfg(windows)]
mod backend {
    use super::*;
    use std::cell::RefCell;
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::*;
    use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::Input::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const WM_REDRAW: u32 = WM_APP + 1;

    struct State {
        overlay: Overlay,
        handler: Handler,
        hwnd: HWND,
        right_down: bool,
        latched: bool,
        aiming: bool,
        pulsing: bool,
        registered: [String; 4],
        keyboard: bool,
        zoom_held: bool,
        zooming: bool,
        born: std::time::Instant,
        animating: bool,
    }

    thread_local!(static STATE: RefCell<Option<State>> = const { RefCell::new(None) });

    pub type Handle = Arc<AtomicIsize>;

    pub fn start(overlay: Overlay, handler: Handler) {
        std::thread::Builder::new()
            .name("overlay".into())
            .spawn(move || run(overlay, handler))
            .expect("overlay thread");
    }

    pub fn poke(handle: &Handle) {
        let hwnd = handle.load(Ordering::Acquire);
        if hwnd != 0 {
            unsafe { PostMessageW(hwnd as HWND, WM_REDRAW, 0, 0) };
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn run(overlay: Overlay, handler: Handler) {
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = wide("CrosshairOverlayWindow");
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = instance;
            wc.lpszClassName = class.as_ptr();
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class.as_ptr(),
                wide("Crosshair").as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return;
            }
            STATE.with(|s| {
                *s.borrow_mut() = Some(State {
                    overlay: overlay.clone(),
                    handler,
                    hwnd,
                    right_down: false,
                    latched: false,
                    aiming: false,
                    pulsing: false,
                    registered: Default::default(),
                    keyboard: false,
                    zoom_held: false,
                    zooming: false,
                    born: std::time::Instant::now(),
                    animating: false,
                })
            });
            overlay.handle.store(hwnd as isize, Ordering::Release);

            // Raw input only observes the mouse; the click still reaches the game untouched.
            let mouse = RAWINPUTDEVICE {
                usUsagePage: 1,
                usUsage: 2,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            };
            RegisterRawInputDevices(&mouse, 1, size_of::<RAWINPUTDEVICE>() as u32);

            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                Some(foreground_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            sync_hotkeys();
            sync_keyboard();
            redraw();

            let mut msg: MSG = zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&msg);
            }
        }
    }

    unsafe extern "system" fn foreground_changed(
        _: HWINEVENTHOOK,
        _: u32,
        hwnd: HWND,
        _: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        let exe = process_name(hwnd);
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                // A latched toggle must not survive Alt-Tab.
                state.right_down = false;
                state.latched = false;
                state.aiming = false;
                (state.handler)(Event::Foreground, &exe);
            }
        });
        redraw();
    }

    unsafe fn process_name(hwnd: HWND) -> String {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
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
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit('\\').next().unwrap_or_default().to_lowercase()
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_REDRAW | WM_DISPLAYCHANGE | WM_DPICHANGED => {
                sync_hotkeys();
                sync_keyboard();
                redraw();
                0
            }
            WM_TIMER if wp == 2 => {
                redraw();
                0
            }
            WM_TIMER => {
                KillTimer(hwnd, wp);
                STATE.with(|s| {
                    if let Some(state) = s.borrow_mut().as_mut() {
                        state.pulsing = false;
                    }
                });
                redraw();
                0
            }
            WM_HOTKEY => {
                let event = match wp {
                    1 => Event::ToggleOverlay,
                    2 => Event::NextStyle,
                    3 => Event::PreviousStyle,
                    _ => Event::NextFavorite,
                };
                STATE.with(|s| {
                    if let Some(state) = s.borrow().as_ref() {
                        (state.handler)(event, "");
                    }
                });
                0
            }
            WM_INPUT => {
                on_mouse(lp);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }

    unsafe fn on_mouse(lp: LPARAM) {
        let mut raw: RAWINPUT = zeroed();
        let mut size = size_of::<RAWINPUT>() as u32;
        let read = GetRawInputData(
            lp as HRAWINPUT,
            RID_INPUT,
            &mut raw as *mut _ as *mut _,
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        );
        if read == u32::MAX {
            return;
        }
        if raw.header.dwType == RIM_TYPEKEYBOARD {
            on_key(raw.data.keyboard.VKey as u32, raw.data.keyboard.Flags as u32 & RI_KEY_BREAK == 0);
            return;
        }
        if raw.header.dwType != RIM_TYPEMOUSE {
            return;
        }
        let flags = raw.data.mouse.Anonymous.Anonymous.usButtonFlags as u32;
        if flags & RI_MOUSE_LEFT_BUTTON_DOWN != 0 {
            start_pulse();
        }
        let down = if flags & RI_MOUSE_RIGHT_BUTTON_DOWN != 0 {
            true
        } else if flags & RI_MOUSE_RIGHT_BUTTON_UP != 0 {
            false
        } else {
            return;
        };
        let changed = STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(state) = s.as_mut() else { return false };
            let mode = state.overlay.scene.lock().unwrap().ads_mode;
            let (latched, aiming) = next_ads(mode, down, state.right_down, state.latched);
            state.right_down = down;
            state.latched = latched;
            let changed = aiming != state.aiming;
            state.aiming = aiming;
            changed
        });
        if changed {
            redraw();
        }
    }

    /// Watches the keyboard only while the magnifier is switched on.
    unsafe fn sync_keyboard() {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(state) = s.as_mut() else { return };
            let wanted = state.overlay.scene.lock().unwrap().zoom_key.is_some();
            if wanted == state.keyboard {
                return;
            }
            let device = RAWINPUTDEVICE {
                usUsagePage: 1,
                usUsage: 6,
                dwFlags: if wanted { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
                hwndTarget: if wanted { state.hwnd } else { null_mut() },
            };
            RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32);
            state.keyboard = wanted;
            if !wanted && state.zooming {
                state.zooming = false;
                (state.handler)(Event::ZoomOff, "");
            }
        });
    }

    unsafe fn on_key(vk: u32, down: bool) {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(state) = s.as_mut() else { return };
            let Some((text, toggle)) = state.overlay.scene.lock().unwrap().zoom_key.clone() else { return };
            let Some((mods, key)) = parse_hotkey(&text) else { return };
            if vk != key {
                return;
            }
            let held = |v: u16| GetAsyncKeyState(v as i32) < 0;
            let mods_ok = [(1, VK_MENU), (2, VK_CONTROL), (4, VK_SHIFT)]
                .iter()
                .all(|&(bit, v)| mods & bit == 0 || held(v));
            let pressed = down && !state.zoom_held && mods_ok;
            state.zoom_held = down;
            let zooming = if toggle {
                state.zooming ^ pressed
            } else if down {
                state.zooming || pressed
            } else {
                false
            };
            if zooming != state.zooming {
                state.zooming = zooming;
                (state.handler)(if zooming { Event::ZoomOn } else { Event::ZoomOff }, "");
            }
        });
    }

    unsafe fn start_pulse() {
        let target = STATE.with(|s| {
            let mut s = s.borrow_mut();
            let state = s.as_mut()?;
            let (visible, pulse) = {
                let scene = state.overlay.scene.lock().unwrap();
                (scene.visible, scene.pulse)
            };
            let (_, ms) = pulse.filter(|_| visible)?;
            state.pulsing = true;
            Some((state.hwnd, ms))
        });
        if let Some((hwnd, ms)) = target {
            SetTimer(hwnd, 1, ms, None);
            redraw();
        }
    }

    /// Registers hotkeys again only when the stored ones changed.
    unsafe fn sync_hotkeys() {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(state) = s.as_mut() else { return };
            let wanted = state.overlay.scene.lock().unwrap().hotkeys.clone();
            if wanted == state.registered {
                return;
            }
            for (index, text) in wanted.iter().enumerate() {
                let id = index as i32 + 1;
                UnregisterHotKey(state.hwnd, id);
                if let Some((mods, key)) = parse_hotkey(text) {
                    if RegisterHotKey(state.hwnd, id, mods | MOD_NOREPEAT, key) == 0 {
                        (state.handler)(Event::HotkeyTaken, text);
                    }
                }
            }
            state.registered = wanted;
        });
    }

    /// Centres on the monitor the foreground window is on, else the primary one.
    unsafe fn target_center() -> POINT {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let r = info.rcMonitor;
        POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 }
    }

    fn redraw() {
        STATE.with(|s| {
            let Ok(mut s) = s.try_borrow_mut() else { return };
            let Some(state) = s.as_mut() else { return };
            let scene = state.overlay.scene.lock().unwrap().clone();
            // The frame timer runs only while something animated is visible.
            let shown = if scene.ads_on && state.aiming { scene.ads_style.as_ref() } else { Some(&scene.style) };
            let animate = scene.visible && shown.is_some_and(|s| !s.animation.is_none());
            unsafe {
                if animate != state.animating {
                    state.animating = animate;
                    if animate {
                        SetTimer(state.hwnd, 2, 33, None);
                    } else {
                        KillTimer(state.hwnd, 2);
                    }
                }
                match frame(&scene, state.aiming, state.pulsing, state.born.elapsed().as_millis() as u64) {
                    Some((size, pixels)) => present(state.hwnd, size as i32, &pixels, scene.offset),
                    None => {
                        ShowWindow(state.hwnd, SW_HIDE);
                    }
                }
            }
        });
    }

    unsafe fn present(hwnd: HWND, size: i32, pixels: &[u8], offset: (i32, i32)) {
        let screen = GetDC(null_mut());
        let memory = CreateCompatibleDC(screen);
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size;
        bmi.bmiHeader.biHeight = -size;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(memory, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !bitmap.is_null() {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len());
            let old = SelectObject(memory, bitmap);
            let center = target_center();
            let position = POINT { x: center.x - size / 2 + offset.0, y: center.y - size / 2 + offset.1 };
            let extent = SIZE { cx: size, cy: size };
            let source = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(hwnd, screen, &position, &extent, memory, &source, 0, &blend, ULW_ALPHA);
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SelectObject(memory, old);
            DeleteObject(bitmap);
        }
        DeleteDC(memory);
        ReleaseDC(null_mut(), screen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_follows_the_button_and_toggle_flips_on_press() {
        assert_eq!(next_ads(AdsMode::Hold, true, false, false), (false, true));
        assert_eq!(next_ads(AdsMode::Hold, false, true, false), (false, false));
        assert_eq!(next_ads(AdsMode::Toggle, true, false, false), (true, true));
        assert_eq!(next_ads(AdsMode::Toggle, false, true, true), (true, true));
        assert_eq!(next_ads(AdsMode::Toggle, true, false, true), (false, false));
    }

    #[test]
    fn parses_stored_hotkeys() {
        assert_eq!(parse_hotkey("CTRL+ALT+UP"), Some((3, 0x26)));
        assert_eq!(parse_hotkey("ctrl+shift+f5"), Some((6, 0x74)));
        assert_eq!(parse_hotkey("CTRL+NOPE"), None);
    }

    #[test]
    fn a_shot_spreads_the_arms() {
        let style = Style::default();
        assert!(pulsed(&style, 18).gap > style.gap);
        assert!(pulsed(&style, 0).gap > style.gap, "always visible");
    }

    #[test]
    fn aiming_hides_or_swaps_only_when_enabled() {
        let mut scene = Scene { visible: true, ads_on: true, ..Scene::default() };
        assert!(frame(&scene, false, false, 0).is_some());
        assert!(frame(&scene, true, false, 0).is_none());
        scene.ads_style = Some(Style::default());
        assert!(frame(&scene, true, false, 0).is_some());
        scene.ads_on = false;
        assert!(frame(&scene, true, false, 0).is_some());
    }
}
