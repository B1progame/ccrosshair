//! The crosshair itself: a click-through window drawn by a per-system backend. It redraws only when
//! something changes and reacts to events (mouse, hotkeys, foreground window) where the system allows.

use cc_core::{contrast, raster, settings::AdsMode, Style};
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
    /// Offsets of single screens, used instead of `offset`.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub monitor_offsets: std::collections::BTreeMap<String, (i32, i32)>,
    /// Show only while the window in front fills its screen.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fullscreen_only: bool,
    /// Watch the background and turn a light crosshair gray over a bright one.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub gray_on_bright: bool,
    /// A game profile is in front, which shows the crosshair even in a window (as in 1.x).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub game_in_front: bool,
    pub hotkeys: [String; 4],
    /// Spread percentage and milliseconds for the left-button fire pulse.
    pub pulse: Option<(i32, u32)>,
    /// What one shot looks like and what counts as one.
    pub fire: Fire,
    /// The magnifier stays on screen without its key being held.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub zoom_live: bool,
    /// The mouse wheel changes the magnification while zoomed; true also keeps it from the game.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub zoom_wheel: Option<bool>,
    /// Activation key of the magnifier and whether it toggles. `None` means the keyboard is not watched.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub zoom_key: Option<(String, bool)>,
    /// Zoom in, out and reset keys; they work while the magnifier is switched on.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub zoom_adjust: [String; 3],
}

/// The choices about the fire pulse beyond its strength and length.
#[derive(Clone, Debug, PartialEq)]
pub struct Fire {
    pub gap_expansion: bool,
    pub opacity_pulse: bool,
    /// Milliseconds between repeats while firing is held; 0 is the press only.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub cadence_ms: u32,
    /// A key that counts like the left button; empty for none.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub key: String,
}

impl Default for Fire {
    fn default() -> Self {
        Self { gap_expansion: true, opacity_pulse: false, cadence_ms: 0, key: String::new() }
    }
}

impl Fire {
    /// How long one shot shows. While held it ends before the next repeat, so each repeat is seen.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn length(&self, duration_ms: u32) -> u32 {
        match self.cadence_ms {
            0 => duration_ms,
            cadence => duration_ms.min((cadence.max(MIN_CADENCE_MS) * 3 / 5).max(MIN_CADENCE_MS / 2)),
        }
    }
}

/// Faster repeats than this could not be seen.
#[cfg_attr(not(windows), allow(dead_code))]
pub const MIN_CADENCE_MS: u32 = 40;

/// Whether the magnifier should be on screen: its key or the live preview asks for it, and it may.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn zoom_wanted(switched_on: bool, allowed: bool, key: bool, live: bool) -> bool {
    switched_on && allowed && (key || live)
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
    /// Magnify more (1), less (-1) or return to 200% (0).
    ZoomStep(i8),
    /// One notch of the mouse wheel while zoomed: up (1) or down (-1).
    ZoomWheel(i8),
    /// Foreground window changed; carries its executable name in lower case.
    Foreground,
    /// The game in front runs as administrator and this app does not; carries its executable name.
    #[cfg_attr(not(windows), allow(dead_code))]
    AdminGame,
    /// The game in front took exclusive full screen; carries its executable name.
    #[cfg_attr(not(windows), allow(dead_code))]
    ExclusiveGame,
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

/// Whether a window counts as full screen: it matches its monitor or covers 98% of it (as in 1.x).
/// Rectangles are left, top, right, bottom.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn covers_monitor(window: [i32; 4], monitor: [i32; 4]) -> bool {
    let size = |r: [i32; 4]| (r[2] - r[0], r[3] - r[1]);
    let ((w, h), (mw, mh)) = (size(window), size(monitor));
    if w < 320 || h < 200 || mw <= 0 || mh <= 0 {
        return false;
    }
    let edges = window.iter().zip(monitor).all(|(a, b)| (a - b).abs() <= 2);
    edges || (w >= mw * 98 / 100 && h >= mh * 98 / 100)
}

/// Full screen as seen over time, so a passing window does not make the crosshair flicker:
/// two sightings in a row switch it on, three switch it off.
#[derive(Default)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Steady {
    pub on: bool,
    against: u8,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Steady {
    pub fn starting(on: bool) -> Self {
        Self { on, against: 0 }
    }

    /// True when the answer changed.
    pub fn sample(&mut self, seen: bool) -> bool {
        self.against = if seen == self.on { 0 } else { self.against + 1 };
        let flip = self.against >= if seen { 2 } else { 3 };
        if flip {
            *self = Self::starting(seen);
        }
        flip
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

/// The crosshair during one shot: spread arms, fainter, or both.
fn shot(style: &Style, percent: i32, fire: &Fire) -> Style {
    let mut out = if fire.gap_expansion { pulsed(style, percent) } else { style.clone() };
    if fire.opacity_pulse {
        for alpha in [&mut out.color_rgba[3], &mut out.outline_rgba[3]] {
            *alpha = (*alpha as u32 * 65 / 100) as u8;
        }
    }
    out
}

/// The crosshair that should be on screen, if any.
fn shown(scene: &Scene, aiming: bool) -> Option<&Style> {
    if !scene.visible {
        return None;
    }
    if scene.ads_on && aiming { scene.ads_style.as_ref() } else { Some(&scene.style) }
}

/// Size and premultiplied BGRA pixels of what should be on screen, if anything. `bright` says the
/// background behind it is bright.
fn frame(scene: &Scene, aiming: bool, pulsing: bool, ms: u64, bright: bool) -> Option<(u32, Vec<u8>)> {
    let style = shown(scene, aiming)?;
    let gray = bright && scene.gray_on_bright && contrast::can_get_lost(style);
    let style = style.frame_at(ms);
    let style = if gray { contrast::grayed(&style) } else { style };
    match scene.pulse {
        Some((percent, _)) if pulsing => Some(raster::render_bgra(&shot(&style, percent, &scene.fire))),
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
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::*;
    use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::Input::*;
    use windows_sys::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const WM_REDRAW: u32 = WM_APP + 1;
    const WM_WHEEL: u32 = WM_APP + 2;
    /// Timer of the repeats while firing is held.
    const TIMER_CADENCE: usize = 5;
    /// Timer that keeps a shown crosshair in front and on the right screen.
    const TIMER_FRONT: usize = 6;
    const FRONT_MS: u32 = 250;

    /// What the wheel hook needs, so that it never has to wait for anything.
    static WHEEL_TARGET: AtomicIsize = AtomicIsize::new(0);
    static WHEEL_KEPT: AtomicBool = AtomicBool::new(false);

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
        /// The activation key asks for the magnifier (held, or latched in toggle mode).
        zoom_key_on: bool,
        /// Left button and fire key as last seen.
        left_down: bool,
        fire_down: bool,
        /// The low-level mouse hook, installed only while the wheel changes the magnification.
        wheel: HHOOK,
        adjust_held: [bool; 3],
        zooming: bool,
        born: std::time::Instant,
        animating: bool,
        /// The full-screen check runs only while "only in full screen" is on.
        watching: bool,
        fullscreen: Steady,
        /// The background is sampled only while a crosshair that could get lost is visible.
        sampling: bool,
        ground: contrast::BrightGround,
        /// Side of the crosshair window last shown.
        size: i32,
        /// Top left corner of the crosshair window while it is shown.
        shown_at: Option<(i32, i32)>,
        /// Windows already checked for administrator rights and for exclusive full screen.
        checked: HWND,
        exclusive: HWND,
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
                    zoom_key_on: false,
                    left_down: false,
                    fire_down: false,
                    wheel: null_mut(),
                    adjust_held: [false; 3],
                    zooming: false,
                    born: std::time::Instant::now(),
                    animating: false,
                    watching: false,
                    fullscreen: Steady::default(),
                    sampling: false,
                    ground: Default::default(),
                    size: 0,
                    shown_at: None,
                    checked: null_mut(),
                    exclusive: null_mut(),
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
        let full = fills_screen(hwnd);
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                // A latched toggle must not survive Alt-Tab.
                state.right_down = false;
                state.latched = false;
                state.aiming = false;
                state.fullscreen = Steady::starting(full);
                (state.handler)(Event::Foreground, &exe);
            }
        });
        redraw();
    }

    /// Whether this window fills its monitor. The desktop itself does not count.
    unsafe fn fills_screen(hwnd: HWND) -> bool {
        if hwnd.is_null() || hwnd == GetShellWindow() || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return false;
        }
        let mut class = [0u16; 32];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        if ["WorkerW", "Progman"].contains(&String::from_utf16_lossy(&class[..len]).as_str()) {
            return false;
        }
        let mut window: RECT = zeroed();
        if GetWindowRect(hwnd, &mut window) == 0 {
            return false;
        }
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
            return false;
        }
        let sides = |r: RECT| [r.left, r.top, r.right, r.bottom];
        covers_monitor(sides(window), sides(info.rcMonitor))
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
            WM_TIMER if wp == 3 => {
                let full = fills_screen(GetForegroundWindow());
                let changed = STATE.with(|s| s.borrow_mut().as_mut().is_some_and(|state| state.fullscreen.sample(full)));
                if changed {
                    redraw();
                }
                0
            }
            WM_TIMER if wp == 4 => {
                let changed = STATE.with(|s| {
                    let mut s = s.borrow_mut();
                    let Some(state) = s.as_mut() else { return false };
                    let scene = state.overlay.scene.lock().unwrap().clone();
                    background(&scene, state.size).is_some_and(|light| state.ground.sample(light))
                });
                if changed {
                    redraw();
                }
                0
            }
            WM_TIMER if wp == TIMER_CADENCE => {
                repeat_fire();
                0
            }
            WM_TIMER if wp == TIMER_FRONT => {
                keep_in_front();
                0
            }
            WM_WHEEL => {
                STATE.with(|s| {
                    if let Some(state) = s.borrow().as_ref() {
                        (state.handler)(Event::ZoomWheel(wp as isize as i8), "");
                    }
                });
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
        if flags & (RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_LEFT_BUTTON_UP) != 0 {
            // A quick click can carry both, so take the press first.
            if flags & RI_MOUSE_LEFT_BUTTON_DOWN != 0 {
                firing(Some(true), None);
            }
            if flags & RI_MOUSE_LEFT_BUTTON_UP != 0 {
                firing(Some(false), None);
            }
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

    /// Watches the keyboard only while the magnifier or a fire key needs it.
    unsafe fn sync_keyboard() {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(state) = s.as_mut() else { return };
            let scene = state.overlay.scene.lock().unwrap().clone();
            let fire_key = scene.pulse.is_some() && parse_hotkey(&scene.fire.key).is_some();
            if !fire_key {
                state.fire_down = false;
            }
            if scene.zoom_key.is_none() {
                state.zoom_key_on = false;
                state.zoom_held = false;
            }
            let wanted = scene.zoom_key.is_some() || fire_key;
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
        });
    }

    fn held(vk: u16) -> bool {
        unsafe { GetAsyncKeyState(vk as i32) < 0 }
    }

    fn mods_held(mods: u32) -> bool {
        [(1, VK_MENU), (2, VK_CONTROL), (4, VK_SHIFT)].iter().all(|&(bit, v)| mods & bit == 0 || held(v))
    }

    /// Starts or ends the magnifier, and with it the wheel hook, to match what is asked for.
    unsafe fn sync_zoom(state: &mut State, scene: &Scene) {
        let allowed = !scene.fullscreen_only || scene.game_in_front || state.fullscreen.on;
        if !allowed {
            state.zoom_key_on = false;
        }
        let wanted = zoom_wanted(scene.zoom_key.is_some(), allowed, state.zoom_key_on, scene.zoom_live);
        if wanted != state.zooming {
            state.zooming = wanted;
            (state.handler)(if wanted { Event::ZoomOn } else { Event::ZoomOff }, "");
        }
        match scene.zoom_wheel.filter(|_| wanted) {
            Some(keep) => {
                WHEEL_KEPT.store(keep, Ordering::Relaxed);
                if state.wheel.is_null() {
                    WHEEL_TARGET.store(state.hwnd as isize, Ordering::Release);
                    state.wheel = SetWindowsHookExW(WH_MOUSE_LL, Some(wheel_hook), GetModuleHandleW(null()), 0);
                }
            }
            None => {
                if !state.wheel.is_null() {
                    UnhookWindowsHookEx(state.wheel);
                    state.wheel = null_mut();
                }
            }
        }
    }

    unsafe extern "system" fn wheel_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 && wp as u32 == WM_MOUSEWHEEL {
            let data = &*(lp as *const MSLLHOOKSTRUCT);
            let delta = (data.mouseData >> 16) as u16 as i16;
            if delta != 0 {
                let target = WHEEL_TARGET.load(Ordering::Acquire) as HWND;
                PostMessageW(target, WM_WHEEL, delta.signum() as isize as usize, 0);
                if WHEEL_KEPT.load(Ordering::Relaxed) {
                    return 1;
                }
            }
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }

    unsafe fn on_key(vk: u32, down: bool) {
        let fire_key = STATE.with(|s| {
            let s = s.borrow();
            let scene = s.as_ref()?.overlay.scene.lock().unwrap();
            parse_hotkey(&scene.fire.key)
        });
        if let Some((mods, key)) = fire_key {
            if vk == key && (!down || mods_held(mods)) {
                firing(None, Some(down));
            }
        }
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(state) = s.as_mut() else { return };
            let scene = state.overlay.scene.lock().unwrap().clone();
            let Some((text, toggle)) = &scene.zoom_key else { return };
            if scene.fullscreen_only && !scene.game_in_front && !state.fullscreen.on {
                return;
            }
            for (i, direction) in [1i8, -1, 0].into_iter().enumerate() {
                let Some((mods, key)) = parse_hotkey(&scene.zoom_adjust[i]) else { continue };
                if vk == key {
                    let pressed = down && !state.adjust_held[i] && mods_held(mods);
                    state.adjust_held[i] = down;
                    if pressed {
                        (state.handler)(Event::ZoomStep(direction), "");
                    }
                }
            }
            let Some((mods, key)) = parse_hotkey(text) else { return };
            if vk != key {
                return;
            }
            let pressed = down && !state.zoom_held && mods_held(mods);
            state.zoom_held = down;
            state.zoom_key_on = if *toggle {
                state.zoom_key_on ^ pressed
            } else {
                down && (state.zoom_key_on || pressed)
            };
            sync_zoom(state, &scene);
        });
    }

    /// Takes a change of the left button or the fire key; a new press is a shot.
    unsafe fn firing(left: Option<bool>, key: Option<bool>) {
        let started = STATE.with(|s| {
            let mut s = s.borrow_mut();
            let state = s.as_mut()?;
            let was = state.left_down || state.fire_down;
            state.left_down = left.unwrap_or(state.left_down);
            state.fire_down = key.unwrap_or(state.fire_down);
            let is = state.left_down || state.fire_down;
            if !is {
                KillTimer(state.hwnd, TIMER_CADENCE);
            }
            let cadence = state.overlay.scene.lock().unwrap().fire.cadence_ms;
            (is && !was).then_some((state.hwnd, cadence))
        });
        let Some((hwnd, cadence)) = started else { return };
        start_pulse();
        if cadence > 0 {
            SetTimer(hwnd, TIMER_CADENCE, cadence.max(MIN_CADENCE_MS), None);
        }
    }

    /// The next shot while firing is held. A release that was never reported ends it too.
    unsafe fn repeat_fire() {
        let still = STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(state) = s.as_mut() else { return false };
            let fire = state.overlay.scene.lock().unwrap().fire.clone();
            // The buttons are physical here, so look at both in case they are swapped.
            state.left_down &= held(VK_LBUTTON) || held(VK_RBUTTON);
            state.fire_down &= parse_hotkey(&fire.key).is_some_and(|(_, k)| held(k as u16));
            let still = fire.cadence_ms > 0 && (state.left_down || state.fire_down);
            if !still {
                KillTimer(state.hwnd, TIMER_CADENCE);
            }
            still
        });
        if still {
            start_pulse();
        }
    }

    unsafe fn start_pulse() {
        let target = STATE.with(|s| {
            let mut s = s.borrow_mut();
            let state = s.as_mut()?;
            let (visible, pulse, length) = {
                let scene = state.overlay.scene.lock().unwrap();
                (scene.visible, scene.pulse, scene.pulse.map(|(_, ms)| scene.fire.length(ms)))
            };
            pulse.filter(|_| visible)?;
            state.pulsing = true;
            Some((state.hwnd, length?))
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

    /// Whether the window in front is a game by its look, for games without a profile.
    fn is_game_window(class: &str, exe: &str) -> bool {
        const PROGRAMS: [&str; 3] = ["javaw.exe", "java.exe", "minecraft.windows.exe"];
        const CLASSES: [&str; 5] = ["GLFW30", "LWJGL", "UnityWndClass", "UnrealWindow", "Valve001"];
        // Steam's own windows use the SDL class too.
        PROGRAMS.contains(&exe) || CLASSES.contains(&class) || (class == "SDL_app" && !exe.starts_with("steam"))
    }

    /// Where a game draws its middle: the centre of its window without title bar and borders. In a
    /// window or maximized above the taskbar that is not the centre of the screen.
    unsafe fn game_center(hwnd: HWND, profile: bool) -> Option<POINT> {
        thread_local!(static SEEN: std::cell::Cell<(isize, bool)> = const { std::cell::Cell::new((0, false)) });
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return None;
        }
        let (mut seen, mut game) = SEEN.get();
        if seen != hwnd as isize {
            let mut class = [0u16; 32];
            let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
            seen = hwnd as isize;
            game = is_game_window(&String::from_utf16_lossy(&class[..len]), &process_name(hwnd));
            SEEN.set((seen, game));
        }
        let mut area: RECT = zeroed();
        let mut origin = POINT { x: 0, y: 0 };
        if !(game || profile) || GetClientRect(hwnd, &mut area) == 0 || ClientToScreen(hwnd, &mut origin) == 0 {
            return None;
        }
        // Smaller than this is a dialog or a launcher's popup, not the game.
        (area.right >= 320 && area.bottom >= 200)
            .then(|| POINT { x: origin.x + area.right / 2, y: origin.y + area.bottom / 2 })
    }

    /// Centre of the game in front, else of the monitor the foreground window is on (else the
    /// primary one), plus that screen's offset.
    unsafe fn target_center(scene: &Scene) -> POINT {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let r = info.rcMonitor;
        let own = (!scene.monitor_offsets.is_empty())
            .then(|| crate::platform::monitors().iter().position(|m| m.0 == monitor as isize))
            .flatten()
            .and_then(|i| scene.monitor_offsets.get(&format!("screen:{i}")));
        let (x, y) = own.copied().unwrap_or(scene.offset);
        let middle = game_center(GetForegroundWindow(), scene.game_in_front)
            .unwrap_or(POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 });
        POINT { x: middle.x + x, y: middle.y + y }
    }

    fn redraw() {
        STATE.with(|s| {
            let Ok(mut s) = s.try_borrow_mut() else { return };
            let Some(state) = s.as_mut() else { return };
            let scene = state.overlay.scene.lock().unwrap().clone();
            let watch = scene.fullscreen_only;
            if watch != state.watching {
                state.watching = watch;
                unsafe {
                    if watch {
                        state.fullscreen = Steady::starting(fills_screen(GetForegroundWindow()));
                        SetTimer(state.hwnd, 3, 500, None);
                    } else {
                        KillTimer(state.hwnd, 3);
                    }
                }
            }
            unsafe { sync_zoom(state, &scene) };
            let mut scene = scene;
            let allowed = !watch || scene.game_in_front || state.fullscreen.on;
            scene.visible &= allowed;
            // The frame timer runs only while something animated is visible.
            let current = shown(&scene, state.aiming);
            let animate = current.is_some_and(|s| !s.animation.is_none());
            let sample = scene.gray_on_bright && current.is_some_and(contrast::can_get_lost);
            unsafe {
                if sample != state.sampling {
                    state.sampling = sample;
                    if sample {
                        // Look once right away, so it does not appear in the wrong color.
                        let side = current.map_or(0, |s| s.canvas_size() as i32);
                        if let Some(light) = background(&scene, side) {
                            state.ground.sample(light);
                        }
                        SetTimer(state.hwnd, 4, 200, None);
                    } else {
                        KillTimer(state.hwnd, 4);
                    }
                }
                if animate != state.animating {
                    state.animating = animate;
                    if animate {
                        SetTimer(state.hwnd, 2, 33, None);
                    } else {
                        KillTimer(state.hwnd, 2);
                    }
                }
                let ms = state.born.elapsed().as_millis() as u64;
                match frame(&scene, state.aiming, state.pulsing, ms, state.ground.on) {
                    Some((size, pixels)) => {
                        state.size = size as i32;
                        if state.shown_at.is_none() {
                            SetTimer(state.hwnd, TIMER_FRONT, FRONT_MS, None);
                        }
                        state.shown_at = Some(present(state.hwnd, size as i32, &pixels, &scene));
                    }
                    None => {
                        ShowWindow(state.hwnd, SW_HIDE);
                        KillTimer(state.hwnd, TIMER_FRONT);
                        state.shown_at = None;
                    }
                }
            }
        });
    }

    /// A game that turns full screen, makes itself topmost or moves to another screen does not
    /// change the window in front, so nothing else reports it.
    unsafe fn keep_in_front() {
        report_front();
        let Some((hwnd, moved)) = STATE.with(|s| {
            let s = s.borrow();
            let state = s.as_ref()?;
            let (x, y) = state.shown_at?;
            let center = target_center(&state.overlay.scene.lock().unwrap());
            Some((state.hwnd, (center.x - state.size / 2, center.y - state.size / 2) != (x, y)))
        }) else {
            return;
        };
        if moved {
            redraw();
        } else if covered(hwnd) {
            raise(hwnd);
        }
    }

    /// Tells the app once about a game that needs the user to change something.
    unsafe fn report_front() {
        let front = GetForegroundWindow();
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(state) = s.as_mut() else { return };
            if !state.overlay.scene.lock().unwrap().game_in_front && !fills_screen(front) {
                return;
            }
            if state.checked != front {
                state.checked = front;
                let mut pid = 0;
                GetWindowThreadProcessId(front, &mut pid);
                if crate::platform::runs_above_us(pid) {
                    (state.handler)(Event::AdminGame, &process_name(front));
                }
            }
            let mut use_state = 0;
            if state.exclusive != front
                && SHQueryUserNotificationState(&mut use_state) == 0
                && use_state == QUNS_RUNNING_D3D_FULL_SCREEN
            {
                state.exclusive = front;
                (state.handler)(Event::ExclusiveGame, &process_name(front));
            }
        });
    }

    /// Whether the window in front, or one filling its screen, lies over the crosshair.
    unsafe fn covered(hwnd: HWND) -> bool {
        let mut own: RECT = zeroed();
        GetWindowRect(hwnd, &mut own);
        let front = GetForegroundWindow();
        let mut above = GetWindow(hwnd, GW_HWNDPREV);
        while !above.is_null() {
            let mut rect: RECT = zeroed();
            let mut common: RECT = zeroed();
            if IsWindowVisible(above) != 0
                && GetWindowRect(above, &mut rect) != 0
                && IntersectRect(&mut common, &own, &rect) != 0
                // Other click-through overlays may stay above; raising over them would never end.
                && (above == front
                    || (GetWindowLongW(above, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0 && fills_screen(above)))
            {
                return true;
            }
            above = GetWindow(above, GW_HWNDPREV);
        }
        false
    }

    unsafe fn raise(hwnd: HWND) {
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }

    /// How light the screen is right around a crosshair window of this size. It looks only
    /// outside the window, so the crosshair never measures itself.
    unsafe fn background(scene: &Scene, size: i32) -> Option<u8> {
        const PATCH: i32 = 4;
        const APART: i32 = 3;
        let half = size / 2 + 1 + APART;
        let side = (half + PATCH) * 2;
        let center = target_center(scene);
        let screen = GetDC(null_mut());
        let memory = CreateCompatibleDC(screen);
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = side;
        bmi.bmiHeader.biHeight = -side;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(memory, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut light = None;
        if !bitmap.is_null() {
            let old = SelectObject(memory, bitmap);
            let corner = (center.x - side / 2, center.y - side / 2);
            if BitBlt(memory, 0, 0, side, side, screen, corner.0, corner.1, SRCCOPY) != 0 {
                GdiFlush();
                let pixels = std::slice::from_raw_parts(bits as *const u8, (side * side * 4) as usize);
                // Left, right, above and below.
                let middle = (side - PATCH) / 2;
                let far = side - PATCH;
                let mut values = Vec::with_capacity((4 * PATCH * PATCH) as usize);
                for (x, y) in [(0, middle), (far, middle), (middle, 0), (middle, far)] {
                    for row in y..y + PATCH {
                        for column in x..x + PATCH {
                            let at = ((row * side + column) * 4) as usize;
                            values.push(contrast::luma(pixels[at + 2], pixels[at + 1], pixels[at]));
                        }
                    }
                }
                light = contrast::median(&mut values);
            }
            SelectObject(memory, old);
            DeleteObject(bitmap);
        }
        DeleteDC(memory);
        ReleaseDC(null_mut(), screen);
        light
    }

    /// Shows the pixels and returns the top left corner used.
    unsafe fn present(hwnd: HWND, size: i32, pixels: &[u8], scene: &Scene) -> (i32, i32) {
        let center = target_center(scene);
        let position = POINT { x: center.x - size / 2, y: center.y - size / 2 };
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
            let extent = SIZE { cx: size, cy: size };
            let source = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(hwnd, screen, &position, &extent, memory, &source, 0, &blend, ULW_ALPHA);
            raise(hwnd);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SelectObject(memory, old);
            DeleteObject(bitmap);
        }
        DeleteDC(memory);
        ReleaseDC(null_mut(), screen);
        (position.x, position.y)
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
    fn full_screen_means_covering_the_monitor() {
        let monitor = [0, 0, 1920, 1080];
        assert!(covers_monitor(monitor, monitor));
        assert!(covers_monitor([-8, -8, 1928, 1088], monitor));
        assert!(!covers_monitor([-8, -8, 1928, 1040], monitor), "maximized above the taskbar");
        assert!(!covers_monitor([0, 0, 300, 100], [0, 0, 300, 100]), "too small to be a game");
    }

    #[test]
    fn full_screen_has_to_last_before_it_counts() {
        let mut steady = Steady::default();
        assert!(!steady.sample(true));
        assert!(steady.sample(true) && steady.on);
        assert!(!steady.sample(false) && !steady.sample(false));
        assert!(!steady.sample(true), "a gap starts the count again");
        assert!(!steady.sample(false) && !steady.sample(false));
        assert!(steady.sample(false) && !steady.on);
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
    fn a_shot_can_spread_fade_or_both() {
        let style = Style::default();
        let fire = Fire::default();
        assert!(shot(&style, 18, &fire).gap > style.gap);
        let faint = shot(&style, 18, &Fire { gap_expansion: false, opacity_pulse: true, ..Fire::default() });
        assert_eq!(faint.gap, style.gap);
        assert!(faint.color_rgba[3] < style.color_rgba[3]);
        assert_eq!(shot(&style, 18, &Fire { gap_expansion: false, ..Fire::default() }), style);
    }

    #[test]
    fn a_repeat_ends_before_the_next_one() {
        let held = |cadence_ms| Fire { cadence_ms, ..Fire::default() };
        assert_eq!(held(0).length(120), 120);
        assert_eq!(held(1000).length(120), 120);
        assert_eq!(held(100).length(120), 60);
        assert_eq!(held(1).length(120), 24);
    }

    #[test]
    fn the_live_preview_needs_the_magnifier_switched_on() {
        assert!(zoom_wanted(true, true, false, true));
        assert!(zoom_wanted(true, true, true, false));
        assert!(!zoom_wanted(true, true, false, false));
        assert!(!zoom_wanted(false, true, true, true));
        assert!(!zoom_wanted(true, false, true, true));
    }

    #[test]
    fn a_bright_background_grays_a_light_crosshair_when_wanted() {
        let mut scene = Scene { visible: true, gray_on_bright: true, ..Scene::default() };
        let plain = frame(&scene, false, false, 0, false).unwrap().1;
        let bright = frame(&scene, false, false, 0, true).unwrap().1;
        assert_ne!(plain, bright);
        scene.gray_on_bright = false;
        assert_eq!(frame(&scene, false, false, 0, true).unwrap().1, plain);
        scene.gray_on_bright = true;
        scene.style.color_rgba = [255, 0, 0, 255];
        assert_eq!(frame(&scene, false, false, 0, true), frame(&scene, false, false, 0, false));
    }

    #[test]
    fn aiming_hides_or_swaps_only_when_enabled() {
        let mut scene = Scene { visible: true, ads_on: true, ..Scene::default() };
        assert!(frame(&scene, false, false, 0, false).is_some());
        assert!(frame(&scene, true, false, 0, false).is_none());
        scene.ads_style = Some(Style::default());
        assert!(frame(&scene, true, false, 0, false).is_some());
        scene.ads_on = false;
        assert!(frame(&scene, true, false, 0, false).is_some());
    }
}
