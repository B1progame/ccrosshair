//! macOS backend: a borderless, click-through NSWindow above everything else. All window work runs
//! on the main thread; a small ticker thread watches the mouse buttons and drives animations.

use super::*;
use dispatch2::DispatchQueue;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Shared {
    /// Set while the ticker has to ask for new frames.
    moving: AtomicBool,
}

pub type Handle = Arc<Shared>;

struct State {
    overlay: Overlay,
    handler: Handler,
    window: Retained<NSWindow>,
    view: Retained<NSImageView>,
    hotkeys: Option<GlobalHotKeyManager>,
    registered: [String; 4],
    keys: Vec<(HotKey, Event)>,
    right_down: bool,
    left_down: bool,
    latched: bool,
    aiming: bool,
    pulse_until: Option<Instant>,
    born: Instant,
    front: String,
}

thread_local!(static STATE: RefCell<Option<State>> = const { RefCell::new(None) });

fn with(action: impl FnOnce(&mut State)) {
    STATE.with(|s| {
        if let Some(state) = s.borrow_mut().as_mut() {
            action(state);
        }
    });
}

fn on_main(action: impl FnOnce(&mut State) + Send + 'static) {
    DispatchQueue::main().exec_async(move || with(action));
}

pub fn poke(_: &Handle) {
    on_main(|state| {
        state.sync_hotkeys();
        state.redraw();
    });
}

pub fn start(overlay: Overlay, handler: Handler) {
    // Deferred to the run loop: the app is still setting itself up when this is called.
    DispatchQueue::main().exec_async(move || init(overlay, handler));
}

fn init(overlay: Overlay, handler: Handler) {
    let Some(mtm) = MainThreadMarker::new() else {
        handler(Event::Unavailable, "The crosshair overlay could not start.");
        return;
    };
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0));
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    window.setHasShadow(false);
    window.setIgnoresMouseEvents(true);
    window.setLevel(NSScreenSaverWindowLevel);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    let view = NSImageView::new(mtm);
    view.setImageScaling(NSImageScaling::ScaleAxesIndependently);
    window.setContentView(Some(&view));

    let hotkeys = GlobalHotKeyManager::new().ok();
    if hotkeys.is_some() {
        GlobalHotKeyEvent::set_event_handler(Some(|e: GlobalHotKeyEvent| {
            if e.state() == HotKeyState::Pressed {
                on_main(move |state| {
                    if let Some(&(_, event)) = state.keys.iter().find(|(key, _)| key.id() == e.id()) {
                        (state.handler)(event, "");
                    }
                });
            }
        }));
    }

    let shared = overlay.handle.clone();
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            overlay,
            handler,
            window,
            view,
            hotkeys,
            registered: Default::default(),
            keys: Vec::new(),
            right_down: false,
            left_down: false,
            latched: false,
            aiming: false,
            pulse_until: None,
            born: Instant::now(),
            front: String::new(),
        });
    });
    with(|state| {
        state.sync_hotkeys();
        state.redraw();
    });
    std::thread::Builder::new()
        .name("overlay-ticker".into())
        .spawn(move || tick(&shared))
        .expect("overlay ticker");
}

/// Reading which buttons are held needs no permission, unlike an event tap.
fn tick(shared: &Shared) {
    let (mut buttons, mut frame_at, mut front_at) = (0, Instant::now(), Instant::now());
    loop {
        std::thread::sleep(Duration::from_millis(10));
        let now = NSEvent::pressedMouseButtons();
        if now != buttons {
            buttons = now;
            on_main(move |state| state.on_buttons(now & 1 != 0, now & 2 != 0));
        }
        if shared.moving.load(Ordering::Relaxed) && frame_at.elapsed() >= Duration::from_millis(33) {
            frame_at = Instant::now();
            on_main(State::redraw);
        }
        if front_at.elapsed() >= Duration::from_millis(500) {
            front_at = Instant::now();
            on_main(State::check_front);
        }
    }
}

impl State {
    fn on_buttons(&mut self, left: bool, right: bool) {
        let (mode, visible, pulse) = {
            let scene = self.overlay.scene.lock().unwrap();
            (scene.ads_mode, scene.visible, scene.pulse)
        };
        let mut changed = false;
        if left && !self.left_down {
            if let Some((_, ms)) = pulse.filter(|_| visible) {
                self.pulse_until = Some(Instant::now() + Duration::from_millis(ms.into()));
                changed = true;
            }
        }
        self.left_down = left;
        if right != self.right_down {
            let (latched, aiming) = next_ads(mode, right, self.right_down, self.latched);
            self.right_down = right;
            self.latched = latched;
            changed |= aiming != self.aiming;
            self.aiming = aiming;
        }
        if changed {
            self.redraw();
        }
    }

    fn check_front(&mut self) {
        let name = NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .and_then(|app| app.executableURL())
            .and_then(|url| url.lastPathComponent())
            .map(|name| name.to_string().to_lowercase())
            .unwrap_or_default();
        if name != self.front {
            self.front = name;
            self.latched = false;
            self.aiming = false;
            (self.handler)(Event::Foreground, &self.front);
            // The screen with keyboard focus may have changed too.
            self.redraw();
        }
    }

    fn sync_hotkeys(&mut self) {
        let wanted = self.overlay.scene.lock().unwrap().hotkeys.clone();
        if wanted == self.registered {
            return;
        }
        let Some(manager) = &self.hotkeys else { return };
        for (key, _) in self.keys.drain(..) {
            let _ = manager.unregister(key);
        }
        let events = [Event::ToggleOverlay, Event::NextStyle, Event::PreviousStyle, Event::NextFavorite];
        for (text, event) in wanted.iter().zip(events) {
            if parse_hotkey(text).is_none() {
                continue;
            }
            let normal = text.to_ascii_uppercase().replace("META", "SUPER").replace("WIN", "SUPER");
            match normal.parse::<HotKey>() {
                Ok(key) if manager.register(key).is_ok() => self.keys.push((key, event)),
                _ => (self.handler)(Event::HotkeyTaken, text),
            }
        }
        self.registered = wanted;
    }

    fn redraw(&mut self) {
        let scene = self.overlay.scene.lock().unwrap().clone();
        let pulsing = self.pulse_until.is_some_and(|at| at > Instant::now());
        if !pulsing {
            self.pulse_until = None;
        }
        let shown = if scene.ads_on && self.aiming { scene.ads_style.as_ref() } else { Some(&scene.style) };
        let animate = scene.visible && shown.is_some_and(|s| !s.animation.is_none());
        self.overlay.handle.moving.store(animate || pulsing, Ordering::Relaxed);
        match frame(&scene, self.aiming, pulsing, self.born.elapsed().as_millis() as u64, false) {
            Some((size, pixels)) => self.present(size, &pixels, scene.offset),
            None => self.window.orderOut(None),
        }
    }

    fn present(&self, size: u32, pixels: &[u8], offset: (i32, i32)) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let Some(screen) = NSScreen::mainScreen(mtm) else { return };
        let side = size as isize;
        // A null plane pointer makes AppKit allocate (premultiplied RGBA) storage itself.
        let bitmap = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(),
                std::ptr::null_mut(),
                side,
                side,
                8,
                4,
                true,
                false,
                NSDeviceRGBColorSpace,
                side * 4,
                32,
            )
        };
        let Some(bitmap) = bitmap else { return };
        let data = bitmap.bitmapData();
        if data.is_null() {
            return;
        }
        // SAFETY: the bitmap was just created with `size * size * 4` bytes.
        let target = unsafe { std::slice::from_raw_parts_mut(data, pixels.len()) };
        for (to, from) in target.chunks_exact_mut(4).zip(pixels.chunks_exact(4)) {
            to.copy_from_slice(&[from[2], from[1], from[0], from[3]]);
        }
        // Sizes are in points; dividing by the scale keeps one crosshair pixel on one screen pixel.
        let scale = screen.backingScaleFactor().max(1.0);
        let points = f64::from(size) / scale;
        let extent = NSSize::new(points, points);
        let image = NSImage::initWithSize(NSImage::alloc(), extent);
        image.addRepresentation(&bitmap);
        self.view.setImage(Some(&image));
        let area = screen.frame();
        let half = f64::from(size / 2) / scale;
        let origin = NSPoint::new(
            area.origin.x + area.size.width / 2.0 - half + f64::from(offset.0) / scale,
            // AppKit counts upwards from the bottom.
            area.origin.y + area.size.height / 2.0 + half - points - f64::from(offset.1) / scale,
        );
        self.window.setFrame_display(NSRect::new(origin, extent), true);
        self.window.orderFrontRegardless();
    }
}
