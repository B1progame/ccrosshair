//! Screen zoom magnifier: captures the centre of the foreground window's monitor,
//! upscales it and shows it in a click-through, capture-excluded overlay.
//! It only reads the screen; it never touches other processes.

#[cfg(not(windows))]
compile_error!("the zoom crate is Windows only");

mod ai;
mod image;
mod win;

use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    /// Nearest neighbour.
    #[serde(alias = "quiet", alias = "eco")]
    Fast,
    /// Bicubic (Catmull-Rom).
    #[default]
    Balanced,
    /// Local 3x super-resolution on luma. Shows `Balanced` frames while the model
    /// loads, and keeps doing so (with `Status::error` set) if it cannot run.
    #[serde(alias = "quality")]
    Ai,
    /// Real-ESRGAN 4x, for graphics cards. Behaves like `Ai` while loading.
    Max,
}

impl Quality {
    #[cfg(windows)]
    pub(crate) fn model(self) -> Option<ai::Model> {
        match self {
            Quality::Ai => Some(ai::Model::Light),
            Quality::Max => Some(ai::Model::Max),
            Quality::Fast | Quality::Balanced => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// 200..=1600
    pub zoom_percent: u32,
    pub quality: Quality,
    /// Side of the square zoom window in physical pixels. 0 = about a third of the monitor.
    pub size_px: u32,
    /// 0 = left edge, 100 = right edge of the monitor.
    pub position_x_percent: u8,
    /// 0 = top edge, 100 = bottom edge of the monitor.
    pub position_y_percent: u8,
    /// Radius in screen pixels of the circle that covers the game's crosshair. 0 = off.
    pub cleanup_radius: u32,
    /// 0..=100
    pub cleanup_strength: u8,
    /// Draws the circle so its size can be chosen.
    pub cleanup_preview: bool,
    /// How long the window grows in when it appears. 0 = at once.
    pub animation_ms: u32,
    /// Screen the window appears on as left, top, right, bottom. `None` is the one being zoomed.
    pub target: Option<[i32; 4]>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            zoom_percent: 200,
            quality: Quality::Balanced,
            size_px: 0,
            position_x_percent: 50,
            position_y_percent: 50,
            cleanup_radius: 0,
            cleanup_strength: 100,
            cleanup_preview: false,
            animation_ms: 0,
            target: None,
        }
    }
}

impl Config {
    fn clamped(mut self) -> Self {
        self.zoom_percent = self.zoom_percent.clamp(200, 1600);
        if self.size_px != 0 {
            self.size_px = self.size_px.clamp(100, 2048);
        }
        self.position_x_percent = self.position_x_percent.min(100);
        self.position_y_percent = self.position_y_percent.min(100);
        self.cleanup_radius = self.cleanup_radius.min(24);
        self.cleanup_strength = self.cleanup_strength.min(100);
        self.animation_ms = self.animation_ms.min(5000);
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    /// "DirectML", "CPU" or "off" (inactive).
    pub backend: &'static str,
    /// Capture + upscale + present time of the last frame.
    pub last_frame_ms: f32,
    pub error: Option<String>,
    /// Local AI model that produced the last frame; empty without one.
    pub model: &'static str,
    /// Side of the screen square that is captured, and of the window it is shown in.
    pub capture_side: u32,
    pub output_side: u32,
    /// Frames shown in the last second.
    pub fps: f32,
    /// Median and 95th percentile of the recent frame times.
    pub frame_p50_ms: f32,
    pub frame_p95_ms: f32,
    /// Frames shown since the magnifier was started.
    pub frames: u64,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            backend: "off",
            last_frame_ms: 0.0,
            error: None,
            model: "",
            capture_side: 0,
            output_side: 0,
            fps: 0.0,
            frame_p50_ms: 0.0,
            frame_p95_ms: 0.0,
            frames: 0,
        }
    }
}

pub(crate) enum Command {
    Active(bool),
    Config(Config),
    Quit,
}

/// Handle to the zoom thread. Dropping it closes the window and joins the thread.
pub struct Zoom {
    commands: Sender<Command>,
    wake: Arc<win::Event>,
    status: Arc<Mutex<Status>>,
    thread: Option<JoinHandle<()>>,
}

impl Zoom {
    /// Starts inactive with `Config::default()`.
    pub fn start() -> Zoom {
        let (commands, receiver) = channel();
        let wake = Arc::new(win::Event::new());
        let status = Arc::new(Mutex::new(Status::default()));
        let (thread_wake, thread_status) = (wake.clone(), status.clone());
        let thread = std::thread::Builder::new()
            .name("zoom".into())
            .spawn(move || win::run(receiver, &thread_wake, &thread_status))
            .map_err(|error| {
                status.lock().unwrap_or_else(|e| e.into_inner()).error = Some(error.to_string());
            })
            .ok();
        Zoom {
            commands,
            wake,
            status,
            thread,
        }
    }

    pub fn set_active(&self, active: bool) {
        self.send(Command::Active(active));
    }

    pub fn set_config(&self, config: Config) {
        self.send(Command::Config(config.clamped()));
    }

    pub fn status(&self) -> Status {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn send(&self, command: Command) {
        if self.commands.send(command).is_ok() {
            self.wake.set();
        }
    }
}

impl Drop for Zoom {
    fn drop(&mut self) {
        self.send(Command::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_is_clamped_and_partial_json_like_input_defaults() {
        let config = Config {
            zoom_percent: 5,
            size_px: 9999,
            position_x_percent: 200,
            ..Config::default()
        }
        .clamped();
        assert_eq!(
            (
                config.zoom_percent,
                config.size_px,
                config.position_x_percent
            ),
            (200, 2048, 100)
        );
    }

    #[test]
    fn idle_handle_reports_off_and_shuts_down() {
        let zoom = Zoom::start();
        zoom.set_config(Config::default());
        assert_eq!(zoom.status(), Status::default());
    }
}
