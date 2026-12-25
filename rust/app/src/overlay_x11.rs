//! Linux backend: an override-redirect ARGB window with an empty input shape. On Wayland it runs
//! through XWayland, where hotkeys and mouse buttons only arrive while an X11 window has focus.

use super::*;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
// Named explicitly: the X protocol has an `Arc` of its own.
use std::sync::Arc;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event as XEvent;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub enum Msg {
    Poke,
    X(XEvent),
    Closed,
}

pub type Handle = Arc<Mutex<Option<Sender<Msg>>>>;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const FRAME: Duration = Duration::from_millis(33);
/// Caps Lock and Num Lock must not disable a hotkey.
const LOCKS: [u16; 4] = [0, 2, 16, 18];
/// Shift, Control, Alt, Super.
const MODIFIERS: u16 = 1 | 4 | 8 | 64;

pub fn poke(handle: &Handle) {
    if let Some(sender) = handle.lock().unwrap().as_ref() {
        let _ = sender.send(Msg::Poke);
    }
}

pub fn start(overlay: Overlay, handler: Handler) {
    let (sender, receiver) = channel();
    *overlay.handle.lock().unwrap() = Some(sender.clone());
    std::thread::Builder::new()
        .name("overlay".into())
        .spawn(move || {
            if let Err(error) = run(&overlay, &handler, sender, receiver) {
                handler(Event::Unavailable, &format!("The crosshair overlay could not start: {error}"));
            }
        })
        .expect("overlay thread");
}

/// The key symbol for the virtual key code `parse_hotkey` returns.
fn keysym(vk: u32) -> Option<u32> {
    Some(match vk {
        0x20 => 0x20,
        0x23 => 0xff57,
        0x24 => 0xff50,
        0x25 => 0xff51,
        0x26 => 0xff52,
        0x27 => 0xff53,
        0x28 => 0xff54,
        0x30..=0x39 => vk,
        0x41..=0x5a => vk + 0x20,
        0x70..=0x87 => 0xffbe + (vk - 0x70),
        _ => return None,
    })
}

/// Windows modifier bits (alt 1, ctrl 2, shift 4, win 8) as an X modifier mask.
fn modmask(mods: u32) -> u16 {
    [(1, 8), (2, 4), (4, 1), (8, 64)]
        .iter()
        .filter(|(bit, _)| mods & bit != 0)
        .fold(0, |mask, (_, x)| mask | x)
}

/// One-pixel-high rectangles covering every pixel whose alpha is above `threshold`.
fn opaque_runs(size: u32, pixels: &[u8], threshold: u8) -> Vec<Rectangle> {
    let mut runs = Vec::new();
    for (y, row) in pixels.chunks_exact(size as usize * 4).enumerate() {
        let mut start = None;
        for x in 0..=size as usize {
            let solid = x < size as usize && row[x * 4 + 3] > threshold;
            match (solid, start) {
                (true, None) => start = Some(x),
                (false, Some(first)) => {
                    runs.push(Rectangle { x: first as i16, y: y as i16, width: (x - first) as u16, height: 1 });
                    start = None;
                }
                _ => {}
            }
        }
    }
    runs
}

struct Atoms {
    active_window: Atom,
    wm_pid: Atom,
    compositor: Atom,
}

struct Surface {
    id: Window,
    gc: Gcontext,
    depth: u8,
    size: u32,
    pixels: Vec<u8>,
    mapped: bool,
}

struct State<'a> {
    conn: Arc<RustConnection>,
    root: Window,
    screen_size: (u16, u16),
    atoms: Atoms,
    window: Surface,
    overlay: &'a Overlay,
    handler: &'a Handler,
    right_down: bool,
    latched: bool,
    aiming: bool,
    pulse_until: Option<Instant>,
    next_frame: Option<Instant>,
    born: Instant,
    registered: [String; 4],
    grabbed: Vec<(u8, u16, Event)>,
    held: Option<u8>,
    released: (u8, u32),
    active: Window,
    raised: Instant,
}

fn run(overlay: &Overlay, handler: &Handler, sender: Sender<Msg>, receiver: Receiver<Msg>) -> Res<()> {
    let (conn, screen_number) = x11rb::connect(None)?;
    let conn = Arc::new(conn);
    let screen = conn.setup().roots[screen_number].clone();
    let root = screen.root;
    conn.shape_query_version()?.reply()?;

    let atom = |name: &str| -> Res<Atom> { Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom) };
    let atoms = Atoms {
        active_window: atom("_NET_ACTIVE_WINDOW")?,
        wm_pid: atom("_NET_WM_PID")?,
        compositor: atom(&format!("_NET_WM_CM_S{screen_number}"))?,
    };

    // A 32-bit visual gives real transparency; without one the shape alone cuts the crosshair out.
    let argb = screen
        .allowed_depths
        .iter()
        .filter(|d| d.depth == 32)
        .flat_map(|d| d.visuals.iter())
        .find(|v| v.class == VisualClass::TRUE_COLOR)
        .map(|v| v.visual_id);
    let (depth, visual) = argb.map_or((screen.root_depth, screen.root_visual), |v| (32, v));
    let colormap = conn.generate_id()?;
    conn.create_colormap(ColormapAlloc::NONE, colormap, root, visual)?;
    let id = conn.generate_id()?;
    conn.create_window(
        depth,
        id,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        visual,
        &CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .override_redirect(1)
            .colormap(colormap)
            .event_mask(EventMask::EXPOSURE | EventMask::VISIBILITY_CHANGE),
    )?
    .check()?;
    // An empty input region: every click goes to whatever is underneath.
    conn.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, id, 0, 0, &[])?
        .check()?;
    conn.change_property8(PropMode::REPLACE, id, AtomEnum::WM_NAME, AtomEnum::STRING, b"Crosshair")?;
    let gc = conn.generate_id()?;
    conn.create_gc(gc, id, &CreateGCAux::new())?;

    conn.change_window_attributes(root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
    if conn.randr_query_version(1, 5).ok().and_then(|c| c.reply().ok()).is_some() {
        conn.randr_select_input(root, randr::NotifyMask::SCREEN_CHANGE)?;
    }
    let mouse = conn.xinput_xi_query_version(2, 2).ok().and_then(|c| c.reply().ok()).is_some();
    if mouse {
        conn.xinput_xi_select_events(
            root,
            &[xinput::EventMask {
                deviceid: xinput::Device::ALL_MASTER.into(),
                mask: vec![xinput::XIEventMask::RAW_BUTTON_PRESS | xinput::XIEventMask::RAW_BUTTON_RELEASE],
            }],
        )?;
    }
    conn.flush()?;

    let reader = conn.clone();
    std::thread::Builder::new().name("overlay-x11".into()).spawn(move || {
        while let Ok(event) = reader.wait_for_event() {
            if sender.send(Msg::X(event)).is_err() {
                return;
            }
        }
        let _ = sender.send(Msg::Closed);
    })?;

    let mut state = State {
        conn,
        root,
        screen_size: (screen.width_in_pixels, screen.height_in_pixels),
        atoms,
        window: Surface { id, gc, depth, size: 0, pixels: Vec::new(), mapped: false },
        overlay,
        handler,
        right_down: false,
        latched: false,
        aiming: false,
        pulse_until: None,
        next_frame: None,
        born: Instant::now(),
        registered: Default::default(),
        grabbed: Vec::new(),
        held: None,
        released: (0, 0),
        active: 0,
        raised: Instant::now(),
    };
    state.active = state.active_window();
    state.sync_hotkeys()?;
    state.redraw()?;

    loop {
        let deadline = [state.next_frame, state.pulse_until].into_iter().flatten().min();
        let message = match deadline {
            Some(at) => receiver.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => receiver.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match message {
            Ok(Msg::Poke) => {
                state.sync_hotkeys()?;
                state.redraw()?;
            }
            Ok(Msg::X(event)) => state.on_event(event)?,
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Msg::Closed) | Err(RecvTimeoutError::Disconnected) => return Err("the X server closed".into()),
        }
        let now = Instant::now();
        let pulse_over = state.pulse_until.is_some_and(|at| at <= now);
        if pulse_over {
            state.pulse_until = None;
        }
        if pulse_over || state.next_frame.is_some_and(|at| at <= now) {
            state.next_frame = None;
            state.redraw()?;
        }
    }
}

impl State<'_> {
    fn on_event(&mut self, event: XEvent) -> Res<()> {
        match event {
            XEvent::XinputRawButtonPress(e) => self.on_button(e.detail, true)?,
            XEvent::XinputRawButtonRelease(e) => self.on_button(e.detail, false)?,
            XEvent::KeyPress(e) => {
                // Auto-repeat shows up as a release and a press with the same time.
                let repeat = self.held == Some(e.detail) || self.released == (e.detail, e.time);
                self.held = Some(e.detail);
                let mods = u16::from(e.state) & MODIFIERS;
                let hit = self.grabbed.iter().find(|(key, mask, _)| *key == e.detail && *mask == mods);
                if let Some(&(_, _, event)) = hit.filter(|_| !repeat) {
                    (self.handler)(event, "");
                }
            }
            XEvent::KeyRelease(e) => {
                self.held = None;
                self.released = (e.detail, e.time);
            }
            XEvent::PropertyNotify(e) if e.atom == self.atoms.active_window => {
                let active = self.active_window();
                if active != self.active {
                    self.active = active;
                    // A latched toggle must not survive switching windows.
                    self.right_down = false;
                    self.latched = false;
                    self.aiming = false;
                    (self.handler)(Event::Foreground, &self.process_name(active));
                    self.redraw()?;
                }
            }
            XEvent::RandrScreenChangeNotify(e) => {
                self.screen_size = (e.width, e.height);
                self.redraw()?;
            }
            XEvent::Expose(e) if e.count == 0 => self.put()?,
            XEvent::VisibilityNotify(e)
                if e.state != Visibility::UNOBSCURED && self.raised.elapsed() > Duration::from_millis(500) =>
            {
                self.raise()?;
            }
            _ => {}
        }
        self.conn.flush()?;
        Ok(())
    }

    fn on_button(&mut self, button: u32, down: bool) -> Res<()> {
        let (mode, visible, pulse) = {
            let scene = self.overlay.scene.lock().unwrap();
            (scene.ads_mode, scene.visible, scene.pulse)
        };
        if button == 1 && down {
            if let Some((_, ms)) = pulse.filter(|_| visible) {
                self.pulse_until = Some(Instant::now() + Duration::from_millis(ms.into()));
                self.redraw()?;
            }
        } else if button == 3 {
            let (latched, aiming) = next_ads(mode, down, self.right_down, self.latched);
            self.right_down = down;
            self.latched = latched;
            if aiming != self.aiming {
                self.aiming = aiming;
                self.redraw()?;
            }
        }
        Ok(())
    }

    fn property(&self, window: Window, atom: Atom, kind: AtomEnum) -> Option<u32> {
        let reply = self.conn.get_property(false, window, atom, kind, 0, 1).ok()?.reply().ok()?;
        let value = reply.value32()?.next();
        value
    }

    fn active_window(&self) -> Window {
        self.property(self.root, self.atoms.active_window, AtomEnum::WINDOW).unwrap_or(0)
    }

    /// Lower-case file name of the program owning a window. Proton games report their `.exe`.
    fn process_name(&self, window: Window) -> String {
        let Some(pid) = self.property(window, self.atoms.wm_pid, AtomEnum::CARDINAL) else {
            return String::new();
        };
        let line = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        let first = line.split(|b| *b == 0).next().unwrap_or_default();
        String::from_utf8_lossy(first)
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_lowercase()
    }

    fn sync_hotkeys(&mut self) -> Res<()> {
        let wanted = self.overlay.scene.lock().unwrap().hotkeys.clone();
        if wanted == self.registered {
            return Ok(());
        }
        self.conn.ungrab_key(Grab::ANY, self.root, ModMask::ANY)?.check()?;
        self.grabbed.clear();
        let setup = self.conn.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let map = self.conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        let per_key = usize::from(map.keysyms_per_keycode).max(1);
        let events = [Event::ToggleOverlay, Event::NextStyle, Event::PreviousStyle, Event::NextFavorite];
        for (text, event) in wanted.iter().zip(events) {
            let Some((mods, vk)) = parse_hotkey(text) else { continue };
            let Some(symbol) = keysym(vk) else { continue };
            let Some(index) = map.keysyms.chunks(per_key).position(|k| k.iter().take(2).any(|s| *s == symbol)) else {
                continue;
            };
            let (code, mask) = (min + index as u8, modmask(mods));
            let mut taken = false;
            for lock in LOCKS {
                let grab = self.conn.grab_key(
                    false,
                    self.root,
                    ModMask::from(mask | lock),
                    code,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                )?;
                taken |= grab.check().is_err();
            }
            if taken {
                (self.handler)(Event::HotkeyTaken, text);
            }
            self.grabbed.push((code, mask, event));
        }
        self.registered = wanted;
        Ok(())
    }

    /// Centre of the monitor the active window is on, else the primary one.
    fn target_center(&self) -> (i32, i32) {
        let whole = (i32::from(self.screen_size.0) / 2, i32::from(self.screen_size.1) / 2);
        let Some(monitors) = self.conn.randr_get_monitors(self.root, true).ok().and_then(|c| c.reply().ok()) else {
            return whole;
        };
        let point = (self.active != 0)
            .then(|| {
                let size = self.conn.get_geometry(self.active).ok()?.reply().ok()?;
                let (x, y) = ((size.width / 2) as i16, (size.height / 2) as i16);
                let at = self.conn.translate_coordinates(self.active, self.root, x, y).ok()?.reply().ok()?;
                Some((i32::from(at.dst_x), i32::from(at.dst_y)))
            })
            .flatten();
        let holds = |m: &randr::MonitorInfo| {
            point.is_some_and(|(x, y)| {
                let (left, top) = (i32::from(m.x), i32::from(m.y));
                x >= left && y >= top && x < left + i32::from(m.width) && y < top + i32::from(m.height)
            })
        };
        let list = &monitors.monitors;
        list.iter()
            .find(|m| holds(m))
            .or_else(|| list.iter().find(|m| m.primary))
            .or_else(|| list.first())
            .map_or(whole, |m| {
                (i32::from(m.x) + i32::from(m.width) / 2, i32::from(m.y) + i32::from(m.height) / 2)
            })
    }

    fn raise(&mut self) -> Res<()> {
        self.raised = Instant::now();
        self.conn
            .configure_window(self.window.id, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?;
        Ok(())
    }

    fn put(&self) -> Res<()> {
        let w = &self.window;
        if w.mapped {
            let side = w.size as u16;
            self.conn
                .put_image(ImageFormat::Z_PIXMAP, w.id, w.gc, side, side, 0, 0, 0, w.depth, &w.pixels)?;
        }
        Ok(())
    }

    fn redraw(&mut self) -> Res<()> {
        let scene = self.overlay.scene.lock().unwrap().clone();
        // Frames are scheduled only while something animated is visible.
        let shown = if scene.ads_on && self.aiming { scene.ads_style.as_ref() } else { Some(&scene.style) };
        let animate = scene.visible && shown.is_some_and(|s| !s.animation.is_none());
        self.next_frame = animate.then(|| self.next_frame.unwrap_or_else(|| Instant::now() + FRAME));
        let pulsing = self.pulse_until.is_some();
        let Some((size, pixels)) = frame(&scene, self.aiming, pulsing, self.born.elapsed().as_millis() as u64, false) else {
            self.conn.unmap_window(self.window.id)?;
            self.window.mapped = false;
            self.conn.flush()?;
            return Ok(());
        };
        let (cx, cy) = self.target_center();
        let half = (size / 2) as i32;
        self.conn.configure_window(
            self.window.id,
            &ConfigureWindowAux::new()
                .x(cx - half + scene.offset.0)
                .y(cy - half + scene.offset.1)
                .width(size)
                .height(size)
                .stack_mode(StackMode::ABOVE),
        )?;
        // Without a compositor alpha is ignored, so the faint edge pixels are cut away too.
        let composited = self.window.depth == 32
            && self.conn.get_selection_owner(self.atoms.compositor)?.reply()?.owner != 0;
        let runs = opaque_runs(size, &pixels, if composited { 0 } else { 127 });
        self.conn.shape_rectangles(
            shape::SO::SET,
            shape::SK::BOUNDING,
            ClipOrdering::UNSORTED,
            self.window.id,
            0,
            0,
            &runs,
        )?;
        self.conn.map_window(self.window.id)?;
        self.window.size = size;
        self.window.pixels = pixels;
        self.window.mapped = true;
        self.put()?;
        self.conn.flush()?;
        Ok(())
    }
}
