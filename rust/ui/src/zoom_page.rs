use crate::settings_page::combo_or_plain;
use crate::state::Ui;
use crate::widgets::{Segmented, Switch};
use cc_core::api::ZoomStatus;
use cc_core::settings::ZoomSettings;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::json;

const MODES: &[&str] = &["Hold", "Toggle"];
const QUALITY: &[&str] = &["Fast", "Balanced", "AI 3x", "AI Max"];
const QUALITY_KEYS: [&str; 4] = ["fast", "balanced", "quality", "max"];

#[component]
pub fn ZoomPage() -> impl IntoView {
    let ui = expect_context::<Ui>();
    let zoom = move || ui.snapshot.get().settings.zoom();
    let change = move |edit: &dyn Fn(&mut ZoomSettings)| {
        let mut z = ui.snapshot.get_untracked().settings.zoom();
        edit(&mut z);
        ui.run("set_zoom", json!({ "zoom": z }));
    };
    let recording = RwSignal::new(false);
    let status = RwSignal::new(None::<ZoomStatus>);
    let poll = set_interval_with_handle(
        move || {
            spawn_local(async move {
                if let Ok(s) = crate::ipc::call::<Option<ZoomStatus>>("zoom_status", json!({})).await {
                    status.try_set(s);
                }
            })
        },
        std::time::Duration::from_secs(1),
    );
    on_cleanup(move || {
        if let Ok(handle) = poll {
            handle.clear();
        }
    });

    let mode = Signal::derive(move || (zoom().activation_mode == "toggle") as usize);
    let quality = Signal::derive(move || match zoom().runtime_mode.as_str() {
        "quality" | "ai" => 2,
        "max" => 3,
        "balanced" => 1,
        _ => 0,
    });
    let enabled = Signal::derive(move || zoom().zoom_enabled);
    let percent = |label: &'static str, min: u32, max: u32, step: u32, get: fn(&ZoomSettings) -> u32, set: fn(&mut ZoomSettings, u32)| {
        view! {
            <label class="line">
                <span>{label}</span>
                <span class="range">
                    <input type="range" min=min max=max step=step prop:value=move || get(&zoom())
                        on:change=move |e| if let Ok(v) = event_target_value(&e).parse() { change(&|z| set(z, v)) }/>
                    <output>{move || format!("{}%", get(&zoom()))}</output>
                </span>
            </label>
        }
    };

    view! {
        <section class="page settings">
            <div class="group">
                <h2>"Zoom"</h2>
                <p>"Magnifies the middle of the screen in its own window. Nothing is read from the game."</p>
                <div class="line">
                    <span>"Zoom"</span>
                    <Switch label="Zoom" checked=enabled on_change=move |v| change(&|z| z.zoom_enabled = v)/>
                </div>
                <div class="reveal" class:open=move || enabled.get()><div>
                    <div class="line">
                        <span>"Activation key"</span>
                        <button class="hotkey" class:recording=move || recording.get()
                            on:click=move |_| recording.set(true)
                            on:blur=move |_| recording.set(false)
                            on:keydown=move |e| {
                                if !recording.get() { return }
                                e.prevent_default();
                                e.stop_propagation();
                                if e.key() == "Escape" { recording.set(false); return }
                                let Some(text) = combo_or_plain(&e) else { return };
                                recording.set(false);
                                change(&|z| z.hotkey_sequence = text.clone());
                            }>
                            {move || if recording.get() { "Press a key".to_string() } else { zoom().hotkey_sequence.replace('+', " ") }}
                        </button>
                    </div>
                    <div class="line">
                        <span>"Activation"</span>
                        <Segmented label="Activation" options=MODES selected=mode on_pick=move |i| change(&|z| z.activation_mode = ["hold", "toggle"][i].into())/>
                    </div>
                    <div class="line">
                        <span>"Quality"</span>
                        <Segmented label="Quality" options=QUALITY selected=quality on_pick=move |i| change(&|z| z.runtime_mode = QUALITY_KEYS[i].into())/>
                    </div>
                    {percent("Magnification", 200, 1600, 50, |z| z.zoom_percent, |z, v| z.zoom_percent = v)}
                    {percent("Window position, across", 0, 100, 1, |z| z.position_x_percent as u32, |z, v| z.position_x_percent = v as u8)}
                    {percent("Window position, down", 0, 100, 1, |z| z.position_y_percent as u32, |z, v| z.position_y_percent = v as u8)}
                    <div class="line">
                        <span>"Hide the crosshair while zoomed"</span>
                        <Switch label="Hide crosshair while zoomed" checked=Signal::derive(move || zoom().hide_crosshair_when_zoomed)
                            on_change=move |v| change(&|z| z.hide_crosshair_when_zoomed = v)/>
                    </div>
                    <div class="line">
                        <span>"Status"</span>
                        <span class="path">{move || match status.get() {
                            Some(ZoomStatus { error: Some(e), .. }) => e,
                            Some(s) if s.last_frame_ms > 0.0 => format!("{} · {:.1} ms a frame", s.backend, s.last_frame_ms),
                            _ => "Ready".to_string(),
                        }}</span>
                    </div>
                </div></div>
            </div>
            <p class="hint">"The AI upscaler is experimental: it sharpens a little and costs more time than Balanced. Zoom can break the rules of competitive games. A single letter as the key also reacts while you type."</p>
        </section>
    }
}
