//! The zoom thread: GDI screen capture and the layered overlay window.

use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::ai::{Model, SuperResolution};
use crate::image::{clean_center, resize, Filter};
use crate::{Command, Config, Quality, Status};

const FRAME: Duration = Duration::from_micros(16_667);
const BORDER_INSET: usize = 10;
const RADIUS: f32 = 18.0;

/// Auto-reset event that wakes the thread when a command is queued.
pub struct Event(HANDLE);

// SAFETY: event handles may be used from any thread.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    pub fn new() -> Self {
        Self(unsafe { CreateEventW(null(), 0, 0, null()) })
    }
    pub fn set(&self) {
        unsafe { SetEvent(self.0) };
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn last_error(what: &str) -> String {
    format!("{what} failed (Windows error {})", unsafe {
        GetLastError()
    })
}

/// A top-down 32 bpp DIB selected into its own memory DC (BGRA byte order).
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    side: usize,
}

impl Surface {
    fn new(side: usize) -> Result<Self, String> {
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = side as i32;
            info.bmiHeader.biHeight = -(side as i32);
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let dc = CreateCompatibleDC(null_mut());
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if dc.is_null() || bitmap.is_null() {
                DeleteDC(dc);
                return Err(last_error("CreateDIBSection"));
            }
            let previous = SelectObject(dc, bitmap);
            Ok(Self {
                dc,
                bitmap,
                previous,
                bits: bits.cast(),
                side,
            })
        }
    }

    fn pixels(&mut self) -> &mut [u8] {
        // SAFETY: the DIB owns side*side*4 bytes for as long as `self` lives.
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.side * self.side * 4) }
    }

    fn sized(slot: &mut Option<Surface>, side: usize) -> Result<&mut Surface, String> {
        if slot.as_ref().is_none_or(|s| s.side != side) {
            *slot = Some(Surface::new(side)?);
        }
        slot.as_mut().ok_or_else(|| "no surface".into())
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// Copies a screen square into `rgb`.
fn capture(
    slot: &mut Option<Surface>,
    x: i32,
    y: i32,
    side: usize,
    rgb: &mut Vec<u8>,
) -> Result<(), String> {
    let surface = Surface::sized(slot, side)?;
    unsafe {
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return Err(last_error("GetDC"));
        }
        let copied = BitBlt(
            surface.dc,
            0,
            0,
            side as i32,
            side as i32,
            screen,
            x,
            y,
            SRCCOPY,
        );
        ReleaseDC(null_mut(), screen);
        if copied == 0 {
            return Err(last_error("screen capture"));
        }
        GdiFlush();
    }
    rgb.clear();
    rgb.reserve(side * side * 3);
    for p in surface.pixels().chunks_exact(4) {
        rgb.extend_from_slice(&[p[2], p[1], p[0]]);
    }
    Ok(())
}

/// Monitor rectangle of the foreground window (primary if there is none).
fn foreground_monitor() -> Result<RECT, String> {
    unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return Err(last_error("GetMonitorInfoW"));
        }
        Ok(info.rcMonitor)
    }
}

/// Where the window goes: `percent` of the free room on the target screen, 0 to 100 each way.
fn placement(screen: [i32; 4], side: i32, x_percent: u8, y_percent: u8) -> (i32, i32) {
    let [left, top, right, bottom] = screen;
    (
        left + (right - left - side).max(0) * x_percent.min(100) as i32 / 100,
        top + (bottom - top - side).max(0) * y_percent.min(100) as i32 / 100,
    )
}

/// Frame times of the last couple of seconds, for the diagnostics.
#[derive(Default)]
struct Timings {
    recent: std::collections::VecDeque<(Instant, f32)>,
    frames: u64,
}

impl Timings {
    fn add(&mut self, now: Instant, ms: f32) {
        self.frames += 1;
        self.recent.push_back((now, ms));
        while self.recent.len() > 120 {
            self.recent.pop_front();
        }
    }

    /// Frames within the second before `now`.
    fn fps(&self, now: Instant) -> f32 {
        self.recent.iter().filter(|(at, _)| now.duration_since(*at) < Duration::from_secs(1)).count() as f32
    }

    fn percentile(&self, percent: usize) -> f32 {
        let mut times: Vec<f32> = self.recent.iter().map(|(_, ms)| *ms).collect();
        times.sort_by(f32::total_cmp);
        times.get((times.len().saturating_sub(1)) * percent / 100).copied().unwrap_or(0.0)
    }
}

/// Signed distance to a rounded square of side `side` (negative inside).
fn distance(x: f32, y: f32, side: f32, radius: f32) -> f32 {
    let half = side / 2.0;
    let qx = (x - half).abs() - (half - radius);
    let qy = (y - half).abs() - (half - radius);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

/// Premultiplied BGRA panel: dark glass with a teal rim and rounded corners.
fn paint_frame(pixels: &mut [u8], side: usize) {
    for (i, p) in pixels.chunks_exact_mut(4).enumerate() {
        let d = distance(
            (i % side) as f32 + 0.5,
            (i / side) as f32 + 0.5,
            side as f32,
            RADIUS,
        );
        let coverage = (0.5 - d).clamp(0.0, 1.0);
        let (r, g, b, a) = if d > -2.0 {
            (111.0, 212.0, 201.0, 180.0)
        } else {
            (15.0, 23.0, 35.0, 235.0)
        };
        let alpha = a / 255.0 * coverage;
        p.copy_from_slice(&[
            (b * alpha) as u8,
            (g * alpha) as u8,
            (r * alpha) as u8,
            (255.0 * alpha) as u8,
        ]);
    }
}

/// Writes the opaque RGB image into the panel, rounding its corners over the frame.
fn paint_image(pixels: &mut [u8], side: usize, rgb: &[u8], view: usize) {
    let radius = RADIUS - BORDER_INSET as f32;
    for y in 0..view {
        let row = &mut pixels[((y + BORDER_INSET) * side + BORDER_INSET) * 4..][..view * 4];
        let corner_row = (y as f32) < radius || (y as f32) >= view as f32 - radius;
        for (x, (out, p)) in row
            .chunks_exact_mut(4)
            .zip(rgb[y * view * 3..].chunks_exact(3))
            .enumerate()
        {
            if corner_row && distance(x as f32 + 0.5, y as f32 + 0.5, view as f32, radius) > 0.0 {
                continue;
            }
            out.copy_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
}

struct Window(HWND);

impl Window {
    /// Click-through, never activated, topmost, and invisible to screen capture.
    fn new() -> Result<Self, String> {
        unsafe extern "system" fn procedure(
            window: HWND,
            message: u32,
            w: WPARAM,
            l: LPARAM,
        ) -> LRESULT {
            if message == WM_NCHITTEST {
                return HTTRANSPARENT as LRESULT;
            }
            DefWindowProcW(window, message, w, l)
        }
        let class: Vec<u16> = "ZoomOverlayWindow\0".encode_utf16().collect();
        unsafe {
            let instance = GetModuleHandleW(null());
            let mut definition: WNDCLASSW = std::mem::zeroed();
            definition.lpfnWndProc = Some(procedure);
            definition.hInstance = instance;
            definition.lpszClassName = class.as_ptr();
            // Fails harmlessly when a previous Zoom already registered it.
            RegisterClassW(&definition);
            let handle = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE,
                class.as_ptr(),
                class.as_ptr(),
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
            if handle.is_null() {
                return Err(last_error("CreateWindowExW"));
            }
            let window = Self(handle);
            // Without exclusion the zoom would capture itself, so refuse to show it.
            if SetWindowDisplayAffinity(handle, WDA_EXCLUDEFROMCAPTURE) == 0 {
                return Err(last_error(
                    "excluding the zoom window from capture (needs Windows 10 2004+)",
                ));
            }
            Ok(window)
        }
    }

    fn present(&self, surface: &Surface, x: i32, y: i32) -> Result<(), String> {
        let position = POINT { x, y };
        let size = SIZE {
            cx: surface.side as i32,
            cy: surface.side as i32,
        };
        let source = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            if UpdateLayeredWindow(
                self.0,
                null_mut(),
                &position,
                &size,
                surface.dc,
                &source,
                0,
                &blend,
                ULW_ALPHA,
            ) == 0
            {
                return Err(last_error("UpdateLayeredWindow"));
            }
            SetWindowPos(
                self.0,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        Ok(())
    }

    fn hide(&self) {
        unsafe { ShowWindow(self.0, SW_HIDE) };
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

#[derive(Default)]
struct Renderer {
    window: Option<Window>,
    source: Option<Surface>,
    panel: Option<Surface>,
    model: Option<SuperResolution>,
    /// Loading can take seconds, so it runs aside while Balanced frames are shown.
    loading: Option<JoinHandle<Result<SuperResolution, String>>>,
    model_error: Option<String>,
    wanted: Option<Model>,
    captured: Vec<u8>,
    enhanced: Vec<u8>,
    scaled: Vec<u8>,
    /// When the window appeared, for the grow-in.
    shown_since: Option<Instant>,
    grown: Option<Surface>,
    shrunk: Vec<u8>,
    /// Capture side, window side and model of the last frame.
    last: (u32, u32, &'static str),
}

/// Size of the growing window relative to its final one: 72% at first, easing out to 100%.
fn growth(elapsed: Duration, total_ms: u32) -> f32 {
    if total_ms == 0 {
        return 1.0;
    }
    let t = (elapsed.as_secs_f32() * 1000.0 / total_ms as f32).min(1.0);
    0.72 + 0.28 * (1.0 - (1.0 - t).powi(3))
}

impl Renderer {
    /// Starts loading once and picks up the result when it is ready.
    fn load_model(&mut self, kind: Model) {
        if self.model.as_ref().is_some_and(|m| m.kind != kind) {
            self.model = None;
        }
        if self.wanted != Some(kind) {
            // A different model was picked: forget the old one's error and loader.
            self.wanted = Some(kind);
            self.model_error = None;
            self.loading = None;
        }
        if self.model.is_some() || self.model_error.is_some() {
            return;
        }
        match self.loading.take() {
            None => self.loading = Some(std::thread::spawn(move || SuperResolution::load(kind))),
            Some(thread) if !thread.is_finished() => self.loading = Some(thread),
            Some(thread) => match thread
                .join()
                .unwrap_or_else(|_| Err("model loading panicked".into()))
            {
                Ok(model) => self.model = Some(model),
                Err(error) => {
                    self.model_error = Some(format!("AI unavailable, using Balanced: {error}"))
                }
            },
        }
    }

    /// Captures and shows one frame; returns the backend that produced it.
    fn frame(&mut self, config: &Config) -> Result<&'static str, String> {
        let kind = config.quality.model();
        if let Some(kind) = kind {
            self.load_model(kind);
        }

        let monitor = foreground_monitor()?;
        let (width, height) = (monitor.right - monitor.left, monitor.bottom - monitor.top);
        let screen = config.target.unwrap_or([monitor.left, monitor.top, monitor.right, monitor.bottom]);
        // The window is sized for the screen it appears on; the capture stays on the zoomed one.
        let edge = (screen[2] - screen[0]).min(screen[3] - screen[1]).max(1);
        let side = if config.size_px == 0 {
            ((edge as f32 * 0.34).round() as i32).clamp(260, 720)
        } else {
            config.size_px as i32
        }
        .min(edge)
        .max(100);
        let view = side as usize - 2 * BORDER_INSET;
        // As in the Python version: the window side divided by the zoom factor.
        let capture_side =
            ((side as f32 * 100.0 / config.zoom_percent as f32).round() as i32).clamp(1, width.min(height).max(1));

        capture(
            &mut self.source,
            monitor.left + (width - capture_side) / 2,
            monitor.top + (height - capture_side) / 2,
            capture_side as usize,
            &mut self.captured,
        )?;

        let source = capture_side as usize;
        if config.cleanup_radius > 0 {
            clean_center(&mut self.captured, source, source, config.cleanup_radius, config.cleanup_strength, config.cleanup_preview);
        }
        let mut backend = "CPU";
        let mut enhanced = false;
        let mut output_side = 0;
        if kind.is_some() {
            if let Some(model) = self.model.as_mut() {
                output_side = model.kind.output_side();
                match model.enhance(&self.captured, source, &mut self.enhanced) {
                    Ok(()) => {
                        backend = model.backend;
                        enhanced = true;
                    }
                    Err(error) => {
                        self.model = None;
                        self.model_error = Some(format!("AI failed, using Balanced: {error}"));
                    }
                }
            }
        }
        let (input, input_side, filter) = if enhanced {
            (&self.enhanced, output_side, Filter::Bilinear)
        } else if config.quality == Quality::Fast {
            (&self.captured, source, Filter::Nearest)
        } else {
            (&self.captured, source, Filter::Bicubic)
        };
        resize::<3>(
            input,
            (input_side, input_side),
            (view, view),
            filter,
            &mut self.scaled,
        );

        let new_size = self.panel.as_ref().is_none_or(|p| p.side != side as usize);
        let panel = Surface::sized(&mut self.panel, side as usize)?;
        if new_size {
            paint_frame(panel.pixels(), side as usize);
        }
        paint_image(panel.pixels(), side as usize, &self.scaled, view);

        if self.window.is_none() {
            self.window = Some(Window::new()?);
        }
        if let Some(window) = &self.window {
            let (x, y) = placement(screen, side, config.position_x_percent, config.position_y_percent);
            let shown = self.shown_since.get_or_insert_with(Instant::now).elapsed();
            let small = (side as f32 * growth(shown, config.animation_ms)).round() as i32;
            if small < side {
                let (from, to) = (side as usize, small as usize);
                resize::<4>(panel.pixels(), (from, from), (to, to), Filter::Bilinear, &mut self.shrunk);
                let grown = Surface::sized(&mut self.grown, to)?;
                grown.pixels().copy_from_slice(&self.shrunk);
                window.present(grown, x + (side - small) / 2, y + (side - small) / 2)?;
            } else {
                self.grown = None;
                window.present(panel, x, y)?;
            }
        }
        let model = match self.model.as_ref().filter(|_| enhanced).map(|m| m.kind) {
            Some(Model::Light) => "Light 3x super-resolution",
            Some(Model::Max) => "Real-ESRGAN 4x",
            None => "",
        };
        self.last = (capture_side as u32, side as u32, model);
        Ok(backend)
    }

    fn hide(&mut self) {
        if let Some(window) = &self.window {
            window.hide();
        }
        // Never show a stale frame or keep screen pixels around while off.
        self.captured = Vec::new();
        self.enhanced = Vec::new();
        self.scaled = Vec::new();
        self.source = None;
        self.panel = None;
        self.grown = None;
        self.shrunk = Vec::new();
        self.shown_since = None;
    }
}

fn pump_messages() {
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
            DispatchMessageW(&message);
        }
    }
}

/// Blocks until a command, a window message or the frame timer (if armed).
fn wait(wake: &Event, timer: HANDLE, delay: Option<Duration>) {
    unsafe {
        let mut handles = [wake.0, timer];
        let mut count = 1;
        let mut timeout = INFINITE;
        if let Some(delay) = delay {
            let due = -((delay.as_nanos() / 100).max(1) as i64);
            if !timer.is_null() && SetWaitableTimer(timer, &due, 0, None, null(), 0) != 0 {
                count = 2;
            } else {
                timeout = delay.as_millis() as u32;
            }
        }
        MsgWaitForMultipleObjects(count, handles.as_mut_ptr(), 0, timeout, QS_ALLINPUT);
    }
}

pub fn run(commands: Receiver<Command>, wake: &Event, status: &Mutex<Status>) {
    // Monitor rectangles and window positions must be in physical pixels.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let timer = unsafe {
        CreateWaitableTimerExW(
            null(),
            null(),
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_ALL_ACCESS,
        )
    };
    let update = |backend, last_frame_ms, error, last: (u32, u32, &'static str), times: &Timings| {
        *status.lock().unwrap_or_else(|e| e.into_inner()) = Status {
            backend,
            last_frame_ms,
            error,
            model: last.2,
            capture_side: last.0,
            output_side: last.1,
            fps: if backend == "off" { 0.0 } else { times.fps(Instant::now()) },
            frame_p50_ms: times.percentile(50),
            frame_p95_ms: times.percentile(95),
            frames: times.frames,
        };
    };
    let mut times = Timings::default();

    let mut renderer = Renderer::default();
    let mut config = Config::default();
    let mut active = false;
    let mut next = Instant::now();
    'main: loop {
        loop {
            match commands.try_recv() {
                Ok(Command::Active(on)) => {
                    if on != active {
                        active = on;
                        next = Instant::now();
                        if !on {
                            renderer.hide();
                            let last = status
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .last_frame_ms;
                            update("off", last, renderer.model_error.clone(), renderer.last, &times);
                        }
                    }
                }
                Ok(Command::Config(new)) => {
                    config = new;
                    next = Instant::now();
                }
                Ok(Command::Quit) | Err(TryRecvError::Disconnected) => break 'main,
                Err(TryRecvError::Empty) => break,
            }
        }
        pump_messages();

        if active && Instant::now() >= next {
            let started = Instant::now();
            let result = renderer.frame(&config);
            let elapsed = started.elapsed();
            let ai_error = renderer
                .model_error
                .clone()
                .filter(|_| config.quality.model().is_some());
            match result {
                Ok(backend) => {
                    let ms = elapsed.as_secs_f32() * 1000.0;
                    times.add(Instant::now(), ms);
                    update(backend, ms, ai_error, renderer.last, &times);
                    next = started + FRAME;
                }
                Err(error) => {
                    // E.g. the secure desktop: hide and retry slowly.
                    renderer.hide();
                    update("off", 0.0, Some(error), renderer.last, &times);
                    next = started + Duration::from_millis(500);
                }
            }
        }
        let delay = active.then(|| next.saturating_duration_since(Instant::now()));
        wait(wake, timer, delay);
    }
    if let Some(thread) = renderer.loading.take() {
        let _ = thread.join();
    }
    drop(renderer);
    if !timer.is_null() {
        unsafe { CloseHandle(timer) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_grows_from_72_percent_and_stops_at_full_size() {
        assert_eq!(growth(Duration::ZERO, 0), 1.0);
        assert!((growth(Duration::ZERO, 180) - 0.72).abs() < 1e-6);
        assert!(growth(Duration::from_millis(90), 180) > 0.9, "eases out");
        assert_eq!(growth(Duration::from_secs(1), 180), 1.0);
    }

    #[test]
    fn the_window_is_placed_on_the_target_screen() {
        let second = [1920, 0, 3200, 1024];
        assert_eq!(placement(second, 300, 0, 0), (1920, 0));
        assert_eq!(placement(second, 300, 100, 100), (2900, 724));
        assert_eq!(placement(second, 300, 50, 50), (2410, 362));
    }

    #[test]
    fn frame_times_give_rate_and_percentiles() {
        let start = Instant::now();
        let mut times = Timings::default();
        for i in 0..200u64 {
            times.add(start + Duration::from_millis(i * 20), if i % 20 == 0 { 40.0 } else { 10.0 });
        }
        let now = start + Duration::from_millis(199 * 20);
        assert_eq!((times.frames, times.fps(now)), (200, 50.0));
        assert_eq!((times.percentile(50), times.percentile(95)), (10.0, 10.0));
        assert_eq!(times.percentile(100), 40.0);
    }

    /// Shows the real magnifier for a moment, so it is opt-in: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn real_frames_grow_in_and_take_the_cleanup() {
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let config = Config { cleanup_radius: 6, cleanup_preview: true, animation_ms: 200, ..Config::default() };
        let mut renderer = Renderer::default();
        renderer.frame(&config).expect("first frame");
        pump_messages();
        let full = renderer.panel.as_ref().map(|p| p.side).expect("panel");
        let first = renderer.grown.as_ref().map(|p| p.side).expect("starts small");
        assert!(first < full * 3 / 4 + 2, "{first} of {full}");
        std::thread::sleep(Duration::from_millis(250));
        renderer.frame(&config).expect("later frame");
        pump_messages();
        assert!(renderer.grown.is_none(), "full size after the animation");
        // The preview circle is in the captured picture.
        assert!(renderer.captured.chunks_exact(3).any(|p| p == [255, 70, 210]));
        renderer.hide();
        assert!(renderer.shown_since.is_none(), "the next activation grows again");
    }

    /// Shows a window briefly, so it is opt-in: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn zoom_window_is_not_in_screen_captures() {
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let window = Window::new().expect("window");
        let mut panel = Surface::new(200).expect("surface");
        for p in panel.pixels().chunks_exact_mut(4) {
            p.copy_from_slice(&[255, 0, 255, 255]); // magenta
        }
        let monitor = foreground_monitor().expect("monitor");
        let (x, y) = (monitor.left + 100, monitor.top + 100);
        window.present(&panel, x, y).expect("present");
        pump_messages();
        std::thread::sleep(Duration::from_millis(300));
        let (mut slot, mut rgb) = (None, Vec::new());
        capture(&mut slot, x, y, 200, &mut rgb).expect("capture");
        let magenta = rgb.chunks_exact(3).filter(|p| *p == [255, 0, 255]).count();
        assert!(magenta < 200 * 200 / 2, "captured {magenta} overlay pixels");
    }
}
