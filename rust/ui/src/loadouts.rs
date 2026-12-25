//! The loadout editor of one game.

use crate::state::Ui;
use crate::widgets::{KeyButton, Reticle, Segmented};
use cc_core::api::Profile;
use cc_core::loadout::{Aim, Loadout, MAX_LOADOUTS};
use leptos::prelude::*;
use serde_json::json;

const AIM: &[&str] = &["As everywhere", "Hide it", "Switch"];
const SPREAD: &[&str] = &["As everywhere", "On", "Off"];

#[component]
pub fn Editor(profile: Profile, on_close: Callback<()>) -> impl IntoView {
    let ui = expect_context::<Ui>();
    let fallback = ui.snapshot.get_untracked().settings.selected_style_id;
    let list = RwSignal::new(profile.editable_loadouts(&fallback));
    let current = RwSignal::new(
        list.with_untracked(|l| l.iter().position(|x| x.loadout_id == profile.active_loadout_id)).unwrap_or(0),
    );
    // "Switch" stays chosen while no second crosshair has been picked yet.
    let switching = RwSignal::new(false);
    let edit = move |change: &dyn Fn(&mut Loadout)| {
        list.update(|l| {
            if let Some(x) = l.get_mut(current.get_untracked()) {
                change(x)
            }
        })
    };
    let value = move || list.with(|l| l.get(current.get()).cloned().unwrap_or_default());
    let style_color = move || {
        ui.definition(&value().style_id)
            .map(|d| format!("#{:02x}{:02x}{:02x}", d.style.color_rgba[0], d.style.color_rgba[1], d.style.color_rgba[2]))
            .unwrap_or_else(|| "#ffffff".into())
    };

    let style_select = move |label: &'static str, get: fn(&Loadout) -> &String, set: fn(&mut Loadout, String)| {
        view! {
            <label class="line">
                <span>{label}</span>
                <select on:change=move |e| { let v = event_target_value(&e); edit(&|l| set(l, v.clone())) }>
                    {move || {
                        let chosen = get(&value()).clone();
                        let empty = chosen.is_empty();
                        view! {
                            <option value="" disabled=true selected=empty>"Choose one"</option>
                            {ui.library.with(|l| l.iter().map(|d| view! {
                                <option value=d.id().to_string() selected=d.id() == chosen>{d.style.display_name.clone()}</option>
                            }).collect_view())}
                        }
                    }}
                </select>
            </label>
        }
    };
    // An unticked box means the crosshair's own colour.
    let color = move |label: &'static str, get: fn(&Loadout) -> &String, set: fn(&mut Loadout, String)| {
        let chosen = move || get(&value()).clone();
        view! {
            <div class="line">
                <label class="check"><input type="checkbox" prop:checked=move || !chosen().is_empty()
                    on:change=move |e| {
                        let v = if event_target_checked(&e) { style_color().to_uppercase() } else { String::new() };
                        edit(&|l| set(l, v.clone()))
                    }/>{label}</label>
                <input type="color" aria-label=label disabled=move || chosen().is_empty()
                    prop:value=move || if chosen().is_empty() { style_color() } else { chosen().to_lowercase() }
                    on:input=move |e| { let v = event_target_value(&e).to_uppercase(); edit(&|l| set(l, v.clone())) }/>
            </div>
        }
    };
    let opacity = move |label: &'static str, get: fn(&Loadout) -> Option<u8>, set: fn(&mut Loadout, Option<u8>)| {
        view! {
            <label class="line">
                <span>{label}</span>
                <span class="range">
                    <input type="range" min="0" max="100" step="5" prop:value=move || get(&value()).unwrap_or(100).to_string()
                        on:input=move |e| { let v: Option<u8> = event_target_value(&e).parse().ok(); if v.is_some() { edit(&|l| set(l, v)) } }/>
                    <output>{move || format!("{}%", get(&value()).unwrap_or(100))}</output>
                </span>
            </label>
        }
    };

    let aim = Signal::derive(move || match value().aim() {
        Aim::Swap(_) => 2,
        _ if switching.get() => 2,
        Aim::Hide => 1,
        Aim::Global => 0,
    });
    let spread = Signal::derive(move || match value().fire_pulse {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    });
    let choice = |v: Option<bool>| match v {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    };
    let widen = Signal::derive(move || choice(value().gap_expansion));
    let fade = Signal::derive(move || choice(value().opacity_pulse));
    let add = move |_: leptos::ev::MouseEvent| {
        let mut copy = value();
        copy.loadout_id = format!("loadout-{}", js_sys::Date::now() as u64);
        copy.name = format!("Loadout {}", list.with_untracked(Vec::len) + 1);
        list.update(|l| l.push(copy));
        current.set(list.with_untracked(Vec::len) - 1);
        switching.set(false);
    };
    let remove = move |_: leptos::ev::MouseEvent| {
        list.update(|l| {
            if l.len() > 1 {
                l.remove(current.get_untracked().min(l.len() - 1));
            }
        });
        current.set(0);
        switching.set(false);
    };
    let save = {
        let profile = profile.clone();
        move |_: leptos::ev::MouseEvent| {
            let loadouts = list.get_untracked();
            let active = loadouts.get(current.get_untracked()).map(|l| l.loadout_id.clone()).unwrap_or_default();
            ui.run("set_loadouts", json!({ "profile": profile.clone(), "loadouts": loadouts, "active": active }));
            on_close.run(());
        }
    };

    view! {
        <div class="scrim" on:click=move |_| on_close.run(())>
            <div class="dialog wide" role="dialog" aria-label="Loadouts" on:click=|e| e.stop_propagation()>
                <div class="head">
                    <span class="mini">{move || view! { <Reticle id=Signal::stored(value().style_id)/> }}</span>
                    <div>
                        <h2>{profile.title.clone()}</h2>
                        <p>"The selected loadout is used in this game. The crosshair hotkeys switch between them."</p>
                    </div>
                </div>
                <div class="chips" role="tablist">
                    {move || list.get().into_iter().enumerate().map(|(i, l)| view! {
                        <button role="tab" class:on=move || current.get() == i aria-selected=move || (current.get() == i).to_string()
                            on:click=move |_| { current.set(i); switching.set(false) }>{l.name}</button>
                    }).collect_view()}
                    <button class="ghost" disabled={move || list.with(Vec::len) >= MAX_LOADOUTS} on:click=add>"Add"</button>
                </div>
                <div class="scroll">
                    <label class="line">
                        <span>"Name"</span>
                        <input maxlength="64" prop:value=move || value().name
                            on:change=move |e| { let v = event_target_value(&e); edit(&|l| l.name = v.clone()) }/>
                    </label>
                    {style_select("Crosshair", |l| &l.style_id, |l, v| l.style_id = v)}
                    {color("Own color", |l| &l.color_hex, |l, v| l.color_hex = v)}
                    {opacity("Opacity", |l| l.opacity_percent, |l, v| l.opacity_percent = v)}
                    {color("Own outline color", |l| &l.outline_color_hex, |l, v| l.outline_color_hex = v)}
                    {opacity("Outline opacity", |l| l.outline_opacity_percent, |l, v| l.outline_opacity_percent = v)}

                    <h3>"While aiming"</h3>
                    <div class="line">
                        <span>"Right mouse button"</span>
                        <Segmented label="While aiming" options=AIM selected=aim on_pick=move |i| {
                            switching.set(i == 2);
                            edit(&|l| {
                                l.hide_on_ads = (i == 1).then_some(true);
                                if i != 2 { l.ads_style_id.clear() }
                            });
                        }/>
                    </div>
                    <Show when=move || aim.get() == 2>
                        {style_select("Aiming crosshair", |l| &l.ads_style_id, |l, v| l.ads_style_id = v)}
                    </Show>
                    <Show when=move || aim.get() != 1>
                        {color("Own color while aiming", |l| &l.ads_color_hex, |l, v| l.ads_color_hex = v)}
                        {opacity("Opacity while aiming", |l| l.ads_opacity_percent, |l, v| l.ads_opacity_percent = v)}
                    </Show>

                    <h3>"Firing and zoom"</h3>
                    <div class="line">
                        <span>"Spread on left click"</span>
                        <Segmented label="Spread" options=SPREAD selected=spread on_pick=move |i| edit(&|l| {
                            l.fire_pulse = [None, Some(true), Some(false)][i];
                            if i != 1 { l.fire_amplitude_percent = None }
                        })/>
                    </div>
                    <Show when=move || spread.get() == 1>
                        <label class="line">
                            <span>"Spread strength"</span>
                            <span class="range">
                                <input type="range" min="0" max="100" step="2" prop:value=move || value().fire_amplitude_percent.unwrap_or(18)
                                    on:input=move |e| if let Ok(v) = event_target_value(&e).parse() { edit(&|l| l.fire_amplitude_percent = Some(v)) }/>
                                <output>{move || format!("{}%", value().fire_amplitude_percent.unwrap_or(18))}</output>
                            </span>
                        </label>
                    </Show>
                    <Show when=move || !ui.snapshot.get().settings.reactive.enabled>
                        <p>"Fire effects are off in Settings, so these choices show nothing until they are on."</p>
                    </Show>
                    <div class="line">
                        <span>"Widen the gap"</span>
                        <Segmented label="Widen the gap" options=SPREAD selected=widen
                            on_pick=move |i| edit(&|l| l.gap_expansion = [None, Some(true), Some(false)][i])/>
                    </div>
                    <div class="line">
                        <span>"Fade briefly"</span>
                        <Segmented label="Opacity pulse" options=SPREAD selected=fade
                            on_pick=move |i| edit(&|l| l.opacity_pulse = [None, Some(true), Some(false)][i])/>
                    </div>
                    <div class="line">
                        <span>"Own fire key"</span>
                        <span class="range">
                            <Show when=move || !value().fire_key_sequence.is_empty()>
                                <button class="ghost" on:click=move |_| edit(&|l| l.fire_key_sequence.clear())>"Remove"</button>
                            </Show>
                            <KeyButton label="Fire key" value=Signal::derive(move || value().fire_key_sequence)
                                on_pick=move |v| edit(&|l| l.fire_key_sequence = v.clone())/>
                        </span>
                    </div>
                    <div class="line">
                        <label class="check"><input type="checkbox" prop:checked=move || value().fire_cadence_ms.is_some()
                            on:change=move |e| {
                                let v = event_target_checked(&e).then(|| ui.snapshot.get_untracked().settings.reactive.fire_cadence_ms());
                                edit(&|l| l.fire_cadence_ms = v)
                            }/>"Own repeat while held"</label>
                        <span class="range">
                            <input type="range" min="0" max="1000" step="20" aria-label="Repeat while held"
                                disabled=move || value().fire_cadence_ms.is_none()
                                prop:value=move || value().fire_cadence_ms.unwrap_or(0)
                                on:input=move |e| if let Ok(v) = event_target_value(&e).parse() { edit(&|l| l.fire_cadence_ms = Some(v)) }/>
                            <output>{move || match value().fire_cadence_ms {
                                None => "—".to_string(),
                                Some(0) => "Press only".to_string(),
                                Some(ms) => format!("{ms} ms"),
                            }}</output>
                        </span>
                    </div>
                    <Show when=move || ui.snapshot.get().platform.zoom>
                        <div class="line">
                            <label class="check"><input type="checkbox" prop:checked=move || value().zoom_percent.is_some()
                                on:change=move |e| {
                                    let v = event_target_checked(&e).then(|| ui.snapshot.get_untracked().settings.zoom().zoom_percent);
                                    edit(&|l| l.zoom_percent = v)
                                }/>"Own magnification"</label>
                            <span class="range">
                                <input type="range" min="200" max="1600" step="50" aria-label="Magnification"
                                    disabled=move || value().zoom_percent.is_none()
                                    prop:value=move || value().zoom_percent.unwrap_or(200)
                                    on:input=move |e| if let Ok(v) = event_target_value(&e).parse() { edit(&|l| l.zoom_percent = Some(v)) }/>
                                <output>{move || value().zoom_percent.map_or("—".to_string(), |v| format!("{v}%"))}</output>
                            </span>
                        </div>
                    </Show>
                </div>
                <div class="row end">
                    <button class="ghost danger" disabled=move || list.with(Vec::len) < 2 on:click=remove>"Remove loadout"</button>
                    <button class="ghost" on:click=move |_| on_close.run(())>"Cancel"</button>
                    <button class="primary" on:click=save>"Save"</button>
                </div>
            </div>
        </div>
    }
}
