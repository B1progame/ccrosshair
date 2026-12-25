use crate::state::Ui;
use crate::widgets::{KeyButton, Segmented, Switch};
use cc_core::api::{BackupPreview, Prefs, Screen, UpdateInfo};
use leptos::task::spawn_local;
use cc_core::settings::{AdsAction, AdsMode};
use leptos::prelude::*;
use serde_json::json;

const ADS: &[&str] = &["Off", "Hold", "Toggle"];
const ACTIONS: &[&str] = &["Hide it", "Switch to another"];
const THEMES: &[&str] = &["System", "Dark", "Light"];
const ACCENTS: [&str; 6] = ["#67D4AE", "#5B9DFF", "#A923E2", "#FF6B8A", "#FFB454", "#C6F24E"];

#[component]
pub fn SettingsPage() -> impl IntoView {
    let ui = expect_context::<Ui>();
    let confirm = RwSignal::new(false);
    let backup = RwSignal::new(None::<BackupPreview>);
    let review = move |_: leptos::ev::MouseEvent| {
        spawn_local(async move {
            match crate::ipc::call::<BackupPreview>("preview_backup", json!({})).await {
                Ok(preview) => {
                    backup.try_set(Some(preview));
                }
                Err(e) => ui.error(e),
            }
        });
    };
    let settings = move || ui.snapshot.get().settings;
    let ads = Signal::derive(move || {
        let r = settings().reactive;
        match (r.ads_on(), r.ads_mode) {
            (false, _) => 0,
            (true, AdsMode::Hold) => 1,
            (true, AdsMode::Toggle) => 2,
        }
    });
    let action = Signal::derive(move || (settings().reactive.ads_action == AdsAction::Swap) as usize);
    let theme = Signal::derive(move || match settings().theme_mode.as_str() {
        "dark" => 1,
        "light" => 2,
        _ => 0,
    });

    let screens = RwSignal::new(Vec::<Screen>::new());
    spawn_local(async move {
        if let Ok(list) = crate::ipc::call::<Vec<Screen>>("get_screens", json!({})).await {
            screens.try_set(list);
        }
    });
    // "" edits the offset every screen shares.
    let screen = RwSignal::new(String::new());
    let position = move || {
        let s = settings();
        match screen.get().as_str() {
            "" => (s.offset_x, s.offset_y),
            id => s.offset_for(id),
        }
    };
    let own_offset = move || settings().monitor_offsets().contains_key(&screen.get());
    let offset = move |label: &'static str, axis: usize| {
        view! {
            <label class="line">
                <span>{label}</span>
                <span class="range">
                    <input type="range" min="-128" max="128" prop:value=move || [position().0, position().1][axis]
                        on:change=move |e| {
                            let Ok(v) = event_target_value(&e).parse::<i32>() else { return };
                            let (mut x, mut y) = position();
                            if axis == 0 { x = v } else { y = v }
                            match screen.get_untracked() {
                                id if id.is_empty() => ui.prefs(Prefs { offset_x: Some(x), offset_y: Some(y), ..Prefs::default() }),
                                id => ui.run("set_monitor_offset", json!({ "screen": id, "offset": [x, y] })),
                            }
                        }/>
                    <output>{move || format!("{} px", [position().0, position().1][axis])}</output>
                </span>
            </label>
        }
    };

    view! {
        <section class="page settings">
            <div class="only" class:off=move || !ui.snapshot.get().platform.mouse>
                <div class="group">
                <h2>"Aiming with the right mouse button"</h2>
                <p>"Works in any window. The click still reaches your game."</p>
                <div class="line">
                    <span>"Behavior"</span>
                    <Segmented label="Right mouse behavior" options=ADS selected=ads on_pick=move |i| ui.prefs(Prefs {
                        ads_enabled: Some(i != 0),
                        ads_mode: (i != 0).then_some(if i == 2 { AdsMode::Toggle } else { AdsMode::Hold }),
                        ..Prefs::default()
                    })/>
                </div>
                <div class="reveal" class:open=move || ads.get() != 0><div>
                    <div class="line">
                        <span>"While aiming"</span>
                        <Segmented label="While aiming" options=ACTIONS selected=action on_pick=move |i| ui.prefs(Prefs {
                            ads_action: Some(if i == 1 { AdsAction::Swap } else { AdsAction::Hide }),
                            ..Prefs::default()
                        })/>
                    </div>
                    <Show when=move || action.get() == 1>
                        <label class="line">
                            <span>"Aiming crosshair"</span>
                            <select on:change=move |e| ui.prefs(Prefs { ads_style_id: Some(event_target_value(&e)), ..Prefs::default() })>
                                <option value="">"Choose one"</option>
                                {move || {
                                    let chosen = settings().reactive.ads_style_id;
                                    ui.library.with(|l| l.iter().map(|d| view! {
                                        <option value=d.id().to_string() selected=d.id() == chosen>{d.style.display_name.clone()}</option>
                                    }).collect_view())
                                }}
                            </select>
                        </label>
                    </Show>
                </div></div>
            </div>
            </div>

            <div class="group">
                <h2>"Appearance"</h2>
                <div class="line">
                    <span>"Theme"</span>
                    <Segmented label="Theme" options=THEMES selected=theme on_pick=move |i| ui.prefs(Prefs {
                        theme: Some(["system", "dark", "light"][i].into()), ..Prefs::default()
                    })/>
                </div>
                <div class="line">
                    <span>"Accent"</span>
                    <div class="swatches">
                        {ACCENTS.map(|c| view! {
                            <button style=format!("--swatch:{c}") aria-label=format!("Accent {c}")
                                class:on=move || settings().accent_color.eq_ignore_ascii_case(c)
                                on:click=move |_| ui.prefs(Prefs { accent: Some(c.into()), ..Prefs::default() })></button>
                        })}
                        <input type="color" aria-label="Custom accent" prop:value=move || settings().accent_color.to_lowercase()
                            on:change=move |e| ui.prefs(Prefs { accent: Some(event_target_value(&e)), ..Prefs::default() })/>
                    </div>
                </div>
                <div class="line">
                    <span>"Reduce motion"</span>
                    <Switch label="Reduce motion" checked=Signal::derive(move || settings().accessibility.reduced_motion)
                        on_change=move |v| ui.prefs(Prefs { reduced_motion: Some(v), ..Prefs::default() })/>
                </div>
            </div>

            <div class="group">
                <h2>"Overlay"</h2>
                <label class="line">
                    <span>"Size of every crosshair"</span>
                    <span class="range">
                        <input type="range" min="50" max="200" step="5" prop:value=move || settings().global_size_percent
                            on:change=move |e| ui.prefs(Prefs { size: event_target_value(&e).parse().ok(), ..Prefs::default() })/>
                        <output>{move || format!("{}%", settings().global_size_percent)}</output>
                    </span>
                </label>
                // Only worth showing with a second screen.
                <Show when=move || { ui.snapshot.get().platform.monitor_offsets && screens.with(|l| l.len() > 1) }>
                    <div class="line">
                        <span>"Position for"</span>
                        <span class="range">
                            <Show when=own_offset>
                                <button class="ghost" on:click=move |_| ui.run("set_monitor_offset", json!({ "screen": screen.get_untracked(), "offset": null }))>
                                    "Use the shared one"
                                </button>
                            </Show>
                            <select aria-label="Screen" on:change=move |e| screen.set(event_target_value(&e))>
                                <option value="">"All screens"</option>
                                {move || screens.get().into_iter().enumerate().map(|(i, s)| view! {
                                    <option value=s.id.clone() selected=move || screen.get_untracked() == format!("screen:{i}")>
                                        {format!("Screen {}, {} × {}{}", i + 1, s.width, s.height, if s.primary { " (main)" } else { "" })}
                                    </option>
                                }).collect_view()}
                            </select>
                        </span>
                    </div>
                </Show>
                {offset("Position, left or right", 0)}
                {offset("Position, up or down", 1)}
                <div class="line" class:off=move || !ui.snapshot.get().platform.fullscreen_only>
                    <span>"Only while something is full screen (a game profile in front also counts)"</span>
                    <Switch label="Fullscreen only" checked=Signal::derive(move || settings().fullscreen_only())
                        on_change=move |v| ui.prefs(Prefs { fullscreen_only: Some(v), ..Prefs::default() })/>
                </div>
                <div class="line" class:off=move || !ui.snapshot.get().platform.gray_on_bright>
                    <span>"Turn gray on bright backgrounds"</span>
                    <Switch label="Gray on bright backgrounds" checked=Signal::derive(move || settings().gray_on_bright())
                        on_change=move |v| ui.prefs(Prefs { gray_on_bright: Some(v), ..Prefs::default() })/>
                </div>
                <div class="line">
                    <span>"Spread on left click"</span>
                    <Switch label="Fire pulse" checked=Signal::derive(move || settings().reactive.pulse_on())
                        on_change=move |v| ui.prefs(Prefs { pulse: Some(v), ..Prefs::default() })/>
                </div>
                <div class="reveal" class:open=move || settings().reactive.pulse_on()><div>
                    <div class="line">
                        <span>"Fire key (counts like the left button)"</span>
                        <span class="range">
                            <Show when=move || !settings().reactive.fire_key().is_empty()>
                                <button class="ghost" on:click=move |_| ui.prefs(Prefs { fire_key: Some(String::new()), ..Prefs::default() })>"Remove"</button>
                            </Show>
                            <KeyButton label="Fire key" value=Signal::derive(move || settings().reactive.fire_key())
                                on_pick=move |v| ui.prefs(Prefs { fire_key: Some(v), ..Prefs::default() })/>
                        </span>
                    </div>
                    <label class="line">
                        <span>"Repeat while held"</span>
                        <span class="range">
                            <input type="range" min="0" max="1000" step="20" prop:value=move || settings().reactive.fire_cadence_ms()
                                on:change=move |e| ui.prefs(Prefs { fire_cadence_ms: event_target_value(&e).parse().ok(), ..Prefs::default() })/>
                            <output>{move || match settings().reactive.fire_cadence_ms() { 0 => "Press only".to_string(), ms => format!("{ms} ms") }}</output>
                        </span>
                    </label>
                    <div class="line">
                        <span>"Widen the gap"</span>
                        <Switch label="Widen the gap" checked=Signal::derive(move || settings().reactive.gap_expansion())
                            on_change=move |v| ui.prefs(Prefs { gap_expansion: Some(v), ..Prefs::default() })/>
                    </div>
                    <div class="line">
                        <span>"Fade briefly"</span>
                        <Switch label="Opacity pulse" checked=Signal::derive(move || settings().reactive.opacity_pulse())
                            on_change=move |v| ui.prefs(Prefs { opacity_pulse: Some(v), ..Prefs::default() })/>
                    </div>
                    <label class="line">
                        <span>"Spread strength"</span>
                        <span class="range">
                            <input type="range" min="0" max="100" step="2" prop:value=move || settings().reactive.fire_amplitude_percent
                                on:change=move |e| ui.prefs(Prefs { pulse_amplitude: event_target_value(&e).parse().ok(), ..Prefs::default() })/>
                            <output>{move || format!("{}%", settings().reactive.fire_amplitude_percent)}</output>
                        </span>
                    </label>
                </div></div>
            </div>

            <div class="only" class:off=move || !ui.snapshot.get().platform.hotkeys>
                <div class="group">
                <h2>"Hotkeys"</h2>
                <p>"Press a button, then the keys you want. Escape cancels."</p>
                {["Show or hide", "Next crosshair", "Previous crosshair", "Next favorite"].into_iter().enumerate()
                    .map(|(i, label)| view! { <Hotkey index=i label/> }).collect_view()}
            </div>
            </div>

            <div class="group">
                <h2>"Startup and files"</h2>
                <div class="line" class:off=move || !ui.snapshot.get().platform.startup>
                    <span>{move || if ui.snapshot.get().platform.os == "windows" { "Start with Windows, in the tray" } else { "Start at login, in the tray" }}</span>
                    <Switch label="Start with Windows" checked=Signal::derive(move || settings().run_on_startup_tray)
                        on_change=move |v| ui.prefs(Prefs { startup: Some(v), ..Prefs::default() })/>
                </div>
                <div class="line">
                    <span class="path">{move || settings().crosshair_storage_path}</span>
                    <button class="ghost" on:click=move |_| leptos::task::spawn_local(async move {
                        if let Err(e) = crate::ipc::call::<serde_json::Value>("open_library_folder", json!({})).await { ui.error(e) }
                    })>"Open folder"</button>
                </div>
                <div class="line">
                    <span>"Settings backup, from before your last change"</span>
                    <button class="ghost" on:click=review>"Review"</button>
                </div>
                <div class="line">
                    <span>"Reset settings. Crosshairs, favorites and game profiles stay."</span>
                    <button class="ghost danger" on:click=move |_| confirm.set(true)>"Reset"</button>
                </div>
            </div>
            <Show when=move || ui.snapshot.get().platform.update><Updates/></Show>
            <About/>
            <p class="hint">"Some games and tournaments forbid overlays. Check the rules before you use one. Borderless mode works best."</p>

            {move || backup.get().map(|preview| view! { <Backup preview on_close=Callback::new(move |()| backup.set(None))/> })}
            <Show when=move || confirm.get()>
                <div class="scrim" on:click=move |_| confirm.set(false)>
                    <div class="dialog" role="alertdialog" aria-label="Reset settings" on:click=|e| e.stop_propagation()>
                        <h2>"Reset settings?"</h2>
                        <p>"Theme, size, aiming and startup options go back to their defaults."</p>
                        <div class="row">
                            <button class="ghost" on:click=move |_| confirm.set(false)>"Cancel"</button>
                            <button class="primary" on:click=move |_| { confirm.set(false); ui.run("reset_settings", json!({})) }>"Reset"</button>
                        </div>
                    </div>
                </div>
            </Show>
        </section>
    }
}

#[component]
fn Backup(preview: BackupPreview, on_close: Callback<()>) -> impl IntoView {
    let ui = expect_context::<Ui>();
    let usable = preview.unavailable.is_empty();
    let same = preview.changed.is_empty();
    let date = String::from(js_sys::Date::new(&(preview.modified_ms as f64).into()).to_locale_string("default", &js_sys::Object::new()));
    let fingerprint = preview.fingerprint.clone();
    let facts = format!(
        "Saved {date}. Game profiles: {}. Collections: {}. Favorites: {}. Zoom quality: {}. Crosshair: {}.",
        preview.games, preview.collections, preview.favorites, preview.zoom_quality,
        if preview.overlay_enabled { "shown" } else { "hidden" },
    );
    view! {
        <div class="scrim" on:click=move |_| on_close.run(())>
            <div class="dialog" role="alertdialog" aria-label="Settings backup" on:click=|e| e.stop_propagation()>
                <h2>"Settings backup"</h2>
                <p>{if usable { facts } else { preview.unavailable.clone() }}</p>
                {usable.then(|| view! {
                    <p>{if same { "It matches the settings in use." } else { "Restoring changes:" }}</p>
                    <ul class="changes">{preview.changed.clone().into_iter().map(|c| view! { <li>{c}</li> }).collect_view()}</ul>
                })}
                <div class="row">
                    <button class="ghost" on:click=move |_| on_close.run(())>"Close"</button>
                    <button class="primary" disabled=!usable || same on:click=move |_| {
                        ui.run("restore_backup", json!({ "fingerprint": fingerprint.clone() }));
                        on_close.run(());
                    }>"Restore"</button>
                </div>
            </div>
        </div>
    }
}

/// "CTRL+ALT+K" from a key press. A plain letter is refused so typing is never captured.
pub fn combo_or_plain(e: &web_sys::KeyboardEvent) -> Option<String> {
    combo(e).or_else(|| {
        let code = e.code();
        code.strip_prefix("Key").or_else(|| code.strip_prefix("Digit")).map(str::to_string)
    })
}

pub fn combo(e: &web_sys::KeyboardEvent) -> Option<String> {
    let key = e.key();
    let name = match key.as_str() {
        "ArrowUp" => "UP".into(),
        "ArrowDown" => "DOWN".into(),
        "ArrowLeft" => "LEFT".into(),
        "ArrowRight" => "RIGHT".into(),
        "Home" => "HOME".into(),
        "End" => "END".into(),
        " " => "SPACE".into(),
        _ => {
            // `code` ignores the keyboard layout's AltGr characters.
            let code = e.code();
            if let Some(c) = code.strip_prefix("Key").or_else(|| code.strip_prefix("Digit")) {
                c.to_string()
            } else if key.len() > 1 && key.starts_with('F') && key[1..].parse::<u32>().is_ok() {
                key.clone()
            } else {
                return None;
            }
        }
    };
    let function = name.len() > 1 && name.starts_with('F') && name[1..].parse::<u32>().is_ok();
    if !(e.ctrl_key() || e.alt_key() || function) {
        return None;
    }
    let mut parts = Vec::new();
    if e.ctrl_key() {
        parts.push("CTRL".to_string());
    }
    if e.alt_key() {
        parts.push("ALT".to_string());
    }
    if e.shift_key() {
        parts.push("SHIFT".to_string());
    }
    parts.push(name);
    Some(parts.join("+"))
}

#[component]
fn Hotkey(index: usize, label: &'static str) -> impl IntoView {
    let ui = expect_context::<Ui>();
    let recording = RwSignal::new(false);
    view! {
        <div class="line">
            <span>{label}</span>
            <button class="hotkey" class:recording=move || recording.get()
                on:click=move |_| recording.set(true)
                on:blur=move |_| recording.set(false)
                on:keydown=move |e| {
                    if !recording.get() { return }
                    e.prevent_default();
                    e.stop_propagation();
                    if e.key() == "Escape" { recording.set(false); return }
                    let Some(text) = combo(&e) else { return };
                    let mut keys = ui.snapshot.get_untracked().settings.hotkeys();
                    if keys.iter().enumerate().any(|(i, k)| i != index && k.eq_ignore_ascii_case(&text)) {
                        ui.error(format!("{} is already used here.", text.replace('+', " ")));
                        return;
                    }
                    keys[index] = text;
                    recording.set(false);
                    ui.prefs(Prefs { hotkeys: Some(keys), ..Prefs::default() });
                }>
                {move || if recording.get() { "Press keys".to_string() }
                    else { ui.snapshot.get().settings.hotkeys()[index].replace('+', " ") }}
            </button>
        </div>
    }
}

#[component]
fn Updates() -> impl IntoView {
    let ui = expect_context::<Ui>();
    let found = RwSignal::new(None::<UpdateInfo>);
    let status = RwSignal::new("".to_string());
    let busy = RwSignal::new(false);
    let percent = RwSignal::new(None::<u8>);
    crate::ipc::listen("update-progress", move |json| percent.try_set(json.parse().ok()).map(drop).unwrap_or(()));

    let check = move || {
        busy.set(true);
        status.set("Checking".into());
        spawn_local(async move {
            match crate::ipc::call::<Option<UpdateInfo>>("check_update", json!({})).await {
                Ok(Some(info)) => {
                    status.set(format!("Version {} is available", info.version));
                    found.set(Some(info));
                }
                Ok(None) => status.set("You have the newest version".into()),
                Err(e) => status.set(e),
            }
            busy.set(false);
        });
    };
    let automatic = Signal::derive(move || {
        ui.snapshot.get().settings.other.get("auto_update_on_startup").and_then(|v| v.as_bool()).unwrap_or(false)
    });
    if automatic.get_untracked() {
        check();
    }
    let install = move |_| {
        busy.set(true);
        spawn_local(async move {
            if let Err(e) = crate::ipc::call::<()>("install_update", json!({})).await {
                status.set(e);
                percent.set(None);
                found.set(None);
                busy.set(false);
            }
        });
    };

    view! {
        <div class="group">
            <h2>"Updates"</h2>
            <div class="line">
                <span>{move || match percent.get() {
                    Some(p) => format!("Downloading {p}%"),
                    None if status.get().is_empty() => "Downloads are verified before they run.".into(),
                    None => status.get(),
                }}</span>
                <Show when=move || found.get().is_some() fallback=move || view! {
                    <button class="ghost" disabled=move || busy.get() on:click=move |_| check()>"Check for updates"</button>
                }>
                    <button class="primary" disabled=move || busy.get() on:click=install>"Install and restart"</button>
                </Show>
            </div>
            <div class="line">
                <span>"Look for updates when this page opens"</span>
                <Switch label="Check automatically" checked=automatic
                    on_change=move |v| ui.prefs(Prefs { auto_update: Some(v), ..Prefs::default() })/>
            </div>
        </div>
    }
}

const LICENSE: &str = include_str!("../../../LICENSE");

#[component]
fn About() -> impl IntoView {
    let license = RwSignal::new(false);
    view! {
        <div class="group">
            <h2>"About"</h2>
            <div class="line">
                <span>"ccrosshair"</span>
                <span class="status">{concat!("Version ", env!("CARGO_PKG_VERSION"))}</span>
            </div>
            <div class="line">
                <span>"Made by B1progame, also known as Benji"</span>
                <span class="status">"github.com/B1progame/ccrosshair"</span>
            </div>
            <div class="line">
                <span>"AI zoom: super-resolution-10 (Apache-2.0), Real-ESRGAN (BSD-3-Clause)"</span>
                <button class="ghost" on:click=move |_| license.set(true)>"License"</button>
            </div>
        </div>
        <Show when=move || license.get()>
            <div class="scrim" on:click=move |_| license.set(false)>
                <div class="dialog license" role="dialog" aria-label="License" on:click=|e| e.stop_propagation()>
                    <h2>"License"</h2>
                    <pre tabindex="0">{LICENSE}</pre>
                    <div class="row">
                        <button class="primary" on:click=move |_| license.set(false)>"Close"</button>
                    </div>
                </div>
            </div>
        </Show>
    }
}
