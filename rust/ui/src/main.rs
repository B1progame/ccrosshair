mod compat;
mod create;
mod games;
mod ipc;
mod library;
mod loadouts;
mod organize;
mod settings_page;
mod state;
mod widgets;
mod zoom_page;

use leptos::prelude::*;
use state::{Page, Ui};
use widgets::{Icon, Reticle, Switch};

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}

#[component]
fn App() -> impl IntoView {
    let ui = Ui::new();
    provide_context(ui);
    ui.boot();

    // Theme, accent and motion preference live on the root element so CSS can do the rest.
    Effect::new(move |_| {
        let s = ui.snapshot.get().settings;
        let Some(root) = document().document_element() else { return };
        let _ = root.set_attribute("data-theme", &s.theme_mode);
        let _ = root.set_attribute("style", &format!("--accent:{}", s.accent_color));
        let _ = root.set_attribute("class", if s.accessibility.reduced_motion { "still" } else { "" });
    });

    Effect::new(move |_| {
        let page = ui.page.get() as usize;
        if let Some(root) = document().document_element() {
            let _ = root.set_attribute("data-page", &page.to_string());
        }
    });

    let keys = window_event_listener(leptos::ev::keydown, move |ev| {
        if (ev.ctrl_key() || ev.meta_key()) && ev.key().eq_ignore_ascii_case("k") {
            ev.prevent_default();
            ui.palette.update(|open| *open = !*open);
        } else if ev.key() == "Escape" {
            ui.palette.set(false);
        }
    });
    on_cleanup(move || keys.remove());

    view! {
        <div class="aura" aria-hidden="true"><i></i><i></i><i></i></div>
        <div class="shell">
            <Rail/>
            <NowBar/>
            <main>
                {move || match ui.page.get() {
                    Page::Library => view! { <library::Library/> }.into_any(),
                    Page::Create => view! { <create::Create/> }.into_any(),
                    Page::Games => view! { <games::Games/> }.into_any(),
                    Page::Zoom => view! { <zoom_page::ZoomPage/> }.into_any(),
                    Page::Settings => view! { <settings_page::SettingsPage/> }.into_any(),
                    Page::Compat => view! { <compat::Compat/> }.into_any(),
                }}
            </main>
        </div>
        <Show when=move || ui.palette.get()><Palette/></Show>
        <GameNotice/>
        <ToastView/>
    }
}

#[component]
fn Rail() -> impl IntoView {
    let ui = expect_context::<Ui>();
    let items = [
        (Page::Library, "Library", "grid"),
        (Page::Create, "Create", "pen"),
        (Page::Games, "Games", "pad"),
        (Page::Zoom, "Zoom", "search"),
        (Page::Settings, "Settings", "sliders"),
        (Page::Compat, "Compat", "gauge"),
    ];
    view! {
        <nav class="rail" aria-label="Sections">
            // The indicator slides to the current section.
            <span class="rail-mark" style:transform=move || {
                // Without a Zoom button, the entries below it sit one place higher.
                let skipped = (ui.page.get() as usize > Page::Zoom as usize && !ui.snapshot.get().platform.zoom) as usize;
                format!("translateY({}px)", (ui.page.get() as usize - skipped) * 68)
            }></span>
            {items.map(|(page, label, icon)| view! {
                <button
                    title=(page == Page::Compat).then_some("Compatibility")
                    class:off=move || page == Page::Zoom && !ui.snapshot.get().platform.zoom
                    class:on=move || ui.page.get() == page
                    aria-current=move || (ui.page.get() == page).then_some("page")
                    on:click=move |_| ui.page.set(page)
                >
                    <Icon name=icon/>
                    <span>{label}</span>
                </button>
            })}
        </nav>
    }
}

#[component]
fn NowBar() -> impl IntoView {
    let ui = expect_context::<Ui>();
    let on = Signal::derive(move || ui.snapshot.get().settings.overlay_enabled);
    let active = Signal::derive(move || ui.snapshot.get().active_style_id);
    view! {
        <header class="now">
            <div class="now-reticle" class:live=move || on.get()>
                <span class="pulse"></span>
                <Reticle id=active/>
            </div>
            <div class="now-text">
                <strong>{move || ui.name_of(&active.get())}</strong>
                <small>{move || {
                    let game = ui.snapshot.get().active_game;
                    if !game.is_empty() { format!("Game profile: {game}") }
                    else if on.get() {
                        let s = ui.snapshot.get();
                        if s.platform.fullscreen_only && s.settings.fullscreen_only() { "Shows in full screen".into() }
                        else { "Showing on screen".into() }
                    }
                    else { "Hidden".into() }
                }}</small>
            </div>
            <button class="search" on:click=move |_| ui.palette.set(true)>
                <Icon name="search"/>
                <span>"Search"</span>
                <kbd>"Ctrl K"</kbd>
            </button>
            <Switch label="Crosshair" checked=on on_change=move |v| ui.set_overlay(v)/>
        </header>
    }
}

#[component]
fn Palette() -> impl IntoView {
    let ui = expect_context::<Ui>();
    let query = RwSignal::new(String::new());
    let cursor = RwSignal::new(0usize);
    let input = NodeRef::<leptos::html::Input>::new();
    Effect::new(move |_| {
        if let Some(el) = input.get() {
            let _ = el.focus();
        }
    });
    let hits = Memo::new(move |_| {
        let q = query.get().to_lowercase();
        ui.library.with(|list| {
            list.iter()
                .filter(|d| q.is_empty() || d.style.display_name.to_lowercase().contains(&q))
                .take(8)
                .map(|d| (d.id().to_string(), d.style.display_name.clone(), d.family.clone()))
                .collect::<Vec<_>>()
        })
    });
    let choose = move |id: String| {
        ui.select(id);
        ui.palette.set(false);
    };

    view! {
        <div class="scrim" on:click=move |_| ui.palette.set(false)>
            <div class="palette" role="dialog" aria-label="Search crosshairs" on:click=|e| e.stop_propagation()>
                <input
                    node_ref=input
                    placeholder="Type a crosshair name"
                    aria-label="Crosshair name"
                    on:input=move |e| { query.set(event_target_value(&e)); cursor.set(0); }
                    on:keydown=move |e| match e.key().as_str() {
                        "ArrowDown" => { e.prevent_default(); cursor.update(|c| *c = (*c + 1).min(hits.get().len().saturating_sub(1))) }
                        "ArrowUp" => { e.prevent_default(); cursor.update(|c| *c = c.saturating_sub(1)) }
                        "Enter" => if let Some(hit) = hits.get().get(cursor.get()) { choose(hit.0.clone()) },
                        _ => {}
                    }
                />
                <ul>
                    {move || hits.get().into_iter().enumerate().map(|(i, (id, name, family))| {
                        let pick = id.clone();
                        view! {
                            <li>
                                <button class:on=move || cursor.get() == i on:click=move |_| choose(pick.clone())>
                                    <span class="mini"><Reticle id=Signal::stored(id.clone())/></span>
                                    <span>{name}</span>
                                    <small>{family}</small>
                                </button>
                            </li>
                        }
                    }).collect_view()}
                </ul>
                <Show when=move || hits.get().is_empty()><p class="empty">"No crosshair has that name."</p></Show>
            </div>
        </div>
    }
}

/// The question or hint about a game the app cannot handle on its own.
#[component]
fn GameNotice() -> impl IntoView {
    let ui = expect_context::<Ui>();
    let close = move |never: bool| ui.run("close_notice", serde_json::json!({ "never": never }));
    let restart = move |_| {
        leptos::task::spawn_local(async move {
            // On success the app closes before an answer arrives.
            if let Err(e) = ipc::call::<()>("restart_as_admin", serde_json::json!({})).await {
                ui.error(e);
            }
        });
    };
    view! {
        {move || {
            let s = ui.snapshot.get();
            if !s.admin_game.is_empty() {
                Some(view! {
                    <div class="scrim">
                        <div class="dialog license" role="dialog" aria-label="Restart as administrator">
                            <h2>"Restart as administrator?"</h2>
                            <p>{format!("{} runs as administrator and ccrosshair does not, so Windows hides its mouse and keyboard from this app. Aiming, fire effects and the zoom keys and wheel do not work there.", s.admin_game)}</p>
                            <p>"Restarting as administrator fixes that. Windows asks you to confirm, and it lasts until you quit the app. It does not help with exclusive full screen."</p>
                            <div class="row end">
                                <button class="ghost" on:click=move |_| close(true)>"Do not ask again"</button>
                                <button class="ghost" on:click=move |_| close(false)>"Not now"</button>
                                <button class="primary" on:click=restart>"Restart as administrator"</button>
                            </div>
                        </div>
                    </div>
                }.into_any())
            } else if !s.exclusive_game.is_empty() {
                Some(view! {
                    <div class="scrim">
                        <div class="dialog license" role="dialog" aria-label="Exclusive full screen">
                            <h2>"Use Borderless"</h2>
                            <p>{format!("{} used exclusive full screen. If the crosshair or the zoom was missing there, choose Borderless or Windowed Fullscreen in the game's video settings.", s.exclusive_game)}</p>
                            <div class="row end">
                                <button class="primary" on:click=move |_| close(false)>"OK"</button>
                            </div>
                        </div>
                    </div>
                }.into_any())
            } else {
                None
            }
        }}
    }
}

#[component]
fn ToastView() -> impl IntoView {
    let ui = expect_context::<Ui>();
    view! {
        <div class="toasts" aria-live="polite">
            {move || ui.toast.get().map(|toast| {
                let undo = toast.undo.clone();
                view! {
                    <div class="toast" class:error=toast.error>
                        <span>{toast.text}</span>
                        {undo.map(|token| view! { <button on:click=move |_| ui.restore(token.clone())>"Undo"</button> })}
                        <button class="icon" aria-label="Dismiss" on:click=move |_| ui.toast.set(None)><Icon name="close"/></button>
                    </div>
                }
            })}
        </div>
    }
}
