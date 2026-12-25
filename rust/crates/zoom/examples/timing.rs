//! Shows the zoom for 2 seconds per quality and prints frame timings.
//! `cargo run --release --example timing [size_px]`

use std::time::{Duration, Instant};

use zoom::{Config, Quality, Zoom};

fn main() {
    let size_px = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(0);
    let zoom = Zoom::start();
    for quality in [Quality::Fast, Quality::Balanced, Quality::Ai, Quality::Max] {
        zoom.set_config(Config {
            quality,
            size_px,
            zoom_percent: 400,
            ..Config::default()
        });
        zoom.set_active(true);
        if matches!(quality, Quality::Ai | Quality::Max) {
            std::thread::sleep(Duration::from_secs(3)); // model loading
        }
        let started = Instant::now();
        let mut samples = Vec::new();
        let mut last = 0.0;
        while started.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(10));
            let status = zoom.status();
            // Skip the first half second while things settle.
            if started.elapsed() > Duration::from_millis(500) && status.last_frame_ms != last {
                last = status.last_frame_ms;
                samples.push(last);
            }
        }
        let status = zoom.status();
        zoom.set_active(false);
        std::thread::sleep(Duration::from_millis(100));
        samples.sort_by(f32::total_cmp);
        let pick = |f: f32| {
            samples
                .get(((samples.len() as f32 - 1.0) * f) as usize)
                .copied()
                .unwrap_or(0.0)
        };
        println!(
            "{quality:?}: backend={} median={:.2} ms p95={:.2} ms samples={} error={:?}",
            status.backend,
            pick(0.5),
            pick(0.95),
            samples.len(),
            status.error
        );
    }
    // The handle is still alive but inactive: the process should be asleep.
    let before = cpu_time();
    std::thread::sleep(Duration::from_secs(2));
    println!(
        "CPU time used during 2 s inactive: {:.1} ms",
        (cpu_time() - before).as_secs_f64() * 1000.0
    );
}

fn cpu_time() -> Duration {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Duration::from_nanos((ticks(kernel) + ticks(user)) * 100)
}
