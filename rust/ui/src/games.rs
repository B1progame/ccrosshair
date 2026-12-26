use crate::ipc;
use crate::state::Ui;
use crate::widgets::{Icon, Reticle, Switch};
use cc_core::api::Profile;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::json;

/// "Borderless fullscreen" for games that only run in a window.
#[component]
fn BorderlessPanel() -> impl IntoView {
    let ui = expect_context::<Ui>();
    let state = ui.borderless;
    view! {
        <div class="group">
            <h2>"Borderless fullscreen"</h2>
            <p>"For a game that only runs in a window. Press the button, switch to the game, and after 5 seconds its frame is removed and it fills the screen. Esc cancels. Nothing is changed inside the game, and you can put it back."</p>
            <div class="row end">
                <Show when=move || !state.get().counting fallback=move || view! {
                    <button class="ghost" on:click=move |_| spawn_local(async { let _ = ipc::call::<()>("borderless_cancel", json!({})).await; })>"Cancel countdown"</button>
                }>
                    <button class="primary" on:click=move |_| ui.borderless_command("borderless_start", json!({}))>"Make a window borderless"</button>
                </Show>
            </div>
            <p class="hint" aria-live="polite">{move || state.get().message}</p>
            {move || {
                let now = state.get();
                let remembered = now.remembered.clone();
                let open: Vec<String> = now.windows.iter().map(|w| w.exe.clone()).collect();
                let changed = now.windows.into_iter().map(|w| {
                    let (id, exe) = (w.id, w.exe.clone());
                    let kept = remembered.contains(&w.exe);
                    view! {
                        <div class="line">
                            <span>{w.title}<small>{format!(" {}", w.exe)}</small></span>
                            {w.game.then(|| view! {
                                <span>"Remember for this game"</span>
                                <Switch label="Remember for this game" checked=Signal::stored(kept)
                                    on_change=move |on| ui.borderless_command("borderless_remember", json!({ "exe": exe.clone(), "on": on }))/>
                            })}
                            <button class="ghost" on:click=move |_| ui.borderless_command("borderless_restore", json!({ "id": id }))>"Restore"</button>
                        </div>
                    }
                }).collect_view();
                // Remembered games that are not open can still be forgotten.
                let others = remembered.into_iter().filter(|exe| !open.contains(exe)).map(|exe| {
                    let name = exe.clone();
                    view! {
                        <div class="line">
                            <span>{format!("{name} is made borderless when it comes to the front")}</span>
                            <button class="ghost" on:click=move |_| ui.borderless_command("borderless_remember", json!({ "exe": exe.clone(), "on": false }))>"Forget"</button>
                        </div>
                    }
                }).collect_view();
                (changed, others)
            }}
        </div>
    }
}

#[component]
pub fn Games() -> impl IntoView {
    let ui = expect_context::<Ui>();
    let found = RwSignal::new(Vec::<Profile>::new());
    let scanning = RwSignal::new(true);
    let query = RwSignal::new(String::new());
    let editing = RwSignal::new(None::<Profile>);
    let scan = move || {
        scanning.set(true);
        spawn_local(async move {
            match ipc::call("scan_games", json!({})).await {
                Ok(list) => found.set(list),
                Err(e) => ui.error(e),
            }
            scanning.set(false);
        });
    };
    scan();

    // Saved profiles first, then everything else the scan found.
    let rows = Memo::new(move |_| {
        let mut all = ui.snapshot.get().profiles;
        for game in found.get() {
            match all.iter_mut().find(|p| p.game_id == game.game_id) {
                Some(saved) if saved.title.starts_with("appid_") => saved.title = game.title,
                Some(_) => {}
                None => all.push(game),
            }
        }
        let q = query.get().to_lowercase();
        all.retain(|p| p.title.to_lowercase().contains(&q));
        all
    });

    view! {
        <section class="page games">
            <Show when=move || ui.snapshot.get().platform.os == "windows"><BorderlessPanel/></Show>
            <div class="toolbar">
                <input type="search" placeholder="Find a game" aria-label="Find a game" on:input=move |e| query.set(event_target_value(&e))/>
                <button class="ghost" disabled=move || scanning.get() on:click=move |_| scan()>
                    {move || if scanning.get() { "Scanning" } else { "Scan again" }}
                </button>
                <button class="ghost" on:click=move |_| ui.run("add_game", json!({}))>"Add game file"</button>
            </div>
            <p class="hint">"When a game with a switch on comes to the front, its crosshair is used. Switching away restores yours."</p>
            <Show when=move || scanning.get() && rows.get().is_empty()>
                <div class="rows">{(0..5).map(|_| view! { <div class="row-card skeleton"></div> }).collect_view()}</div>
            </Show>
            <Show when=move || !scanning.get() && rows.get().is_empty()>
                <p class="empty">"No games found. Add the game's .exe file."</p>
            </Show>
            <div class="rows">
                <For each=move || rows.get()
                    key=|p| (p.game_id.clone(), p.title.clone(), p.enabled, p.crosshair(), p.active_loadout_id.clone(), p.loadouts.len())
                    children=move |profile| {
                        let current = profile.crosshair();
                        let style_id = if current.is_empty() { ui.snapshot.get_untracked().settings.selected_style_id } else { current };
                        let save = {
                            let profile = profile.clone();
                            move |style: String, enabled: bool| ui.run("set_game", json!({
                                "profile": profile.clone(), "styleId": style, "enabled": enabled
                            }))
                        };
                        let toggle = { let save = save.clone(); let id = style_id.clone(); move |on| save(id.clone(), on) };
                        let enabled = profile.enabled;
                        let chosen = style_id.clone();
                        let edit = profile.clone();
                        // The name of the loadout in use, when there is a choice.
                        let loadout = profile.loadout().filter(|_| profile.loadouts.len() > 1).map(|l| l.name);
                        view! {
                            <div class="row-card" class:on=enabled>
                                <span class="mini"><Reticle id=Signal::stored(style_id)/></span>
                                <div><strong>{profile.title.clone()}</strong><small>{profile.source.clone()}{loadout.map(|name| format!(" · {name}"))}</small></div>
                                <select aria-label=format!("Crosshair for {}", profile.title)
                                    on:change=move |e| save(event_target_value(&e), true)>
                                    {move || ui.library.with(|l| l.iter().map(|d| view! {
                                        <option value=d.id().to_string() selected=d.id() == chosen>{d.style.display_name.clone()}</option>
                                    }).collect_view())}
                                </select>
                                <button class="icon" title="Loadouts" aria-label=format!("Loadouts for {}", profile.title)
                                    on:click=move |_| editing.set(Some(edit.clone()))><Icon name="sliders"/></button>
                                <Switch label="Use this profile" checked=Signal::stored(enabled) on_change=toggle/>
                            </div>
                        }
                    }/>
            </div>
            {move || editing.get().map(|profile| view! {
                <crate::loadouts::Editor profile on_close=Callback::new(move |()| editing.set(None))/>
            })}
        </section>
    }
}
