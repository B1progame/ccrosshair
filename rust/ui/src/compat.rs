//! What this computer can capture, how the magnifier is doing, and where games keep their own switches.

use crate::state::Ui;
use cc_core::api::{DisplayProbe, ZoomStatus};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::json;

#[component]
pub fn Compat() -> impl IntoView {
    let ui = expect_context::<Ui>();
    let status = RwSignal::new(None::<ZoomStatus>);
    let read = move || {
        spawn_local(async move {
            if let Ok(s) = crate::ipc::call::<Option<ZoomStatus>>("zoom_status", json!({})).await {
                status.try_set(s);
            }
        })
    };
    read();
    let poll = set_interval_with_handle(read, std::time::Duration::from_secs(1));
    on_cleanup(move || {
        if let Ok(handle) = poll {
            handle.clear();
        }
    });

    let displays = RwSignal::new(None::<Vec<DisplayProbe>>);
    let test = move |_: leptos::ev::MouseEvent| {
        spawn_local(async move {
            match crate::ipc::call::<Vec<DisplayProbe>>("probe_displays", json!({})).await {
                Ok(list) => {
                    displays.try_set(Some(list));
                }
                Err(e) => ui.error(e),
            }
        });
    };
    let report = RwSignal::new(None::<String>);
    let preview = move |_: leptos::ev::MouseEvent| {
        spawn_local(async move {
            match crate::ipc::call::<String>("diagnostics_report", json!({})).await {
                Ok(text) => {
                    report.try_set(Some(text));
                }
                Err(e) => ui.error(e),
            }
        });
    };
    let export = move |_: leptos::ev::MouseEvent| {
        let Some(text) = report.get_untracked() else { return };
        spawn_local(async move {
            match crate::ipc::call::<bool>("save_report", json!({ "text": text })).await {
                Ok(true) => ui.say("Report saved"),
                Ok(false) => {}
                Err(e) => ui.error(e),
            }
        });
    };
    let guide = move |game: &'static str| {
        spawn_local(async move {
            if let Err(e) = crate::ipc::call::<()>("open_guide", json!({ "game": game })).await {
                ui.error(e);
            }
        });
    };

    let facts = move || {
        let s = status.get().unwrap_or_default();
        let measured = s.frames > 0;
        let or = move |text: String| if measured { text } else { "Not measured".to_string() };
        [
            ("Backend", or(s.backend.clone())),
            ("Local model", if s.model.is_empty() { "None, plain scaling".into() } else { s.model.clone() }),
            ("Captured", or(format!("{0} × {0} px", s.capture_side))),
            ("Shown at", or(format!("{0} × {0} px", s.output_side))),
            ("Frames a second", or(format!("{:.0}", s.fps))),
            ("Frame time, median", or(format!("{:.1} ms", s.frame_p50_ms))),
            ("Frame time, 95th", or(format!("{:.1} ms", s.frame_p95_ms))),
            ("Frames shown", or(s.frames.to_string())),
        ]
    };

    view! {
        <section class="page settings">
            <div class="group">
                <h2>"Screen capture"</h2>
                <p>"Zoom and the gray switching read the screen. The test takes a 2 by 2 pixel picture of each screen and drops it. It cannot tell whether an exclusive full screen or protected game can be read."</p>
                <div class="line">
                    <span>"Connected screens"</span>
                    <button class="ghost" on:click=test>"Test capture"</button>
                </div>
                {move || displays.get().map(|list| {
                    if list.is_empty() {
                        return view! { <p>"The test is only available on Windows."</p> }.into_any();
                    }
                    list.into_iter().enumerate().map(|(i, d)| view! {
                        <div class="line guide">
                            <div>
                                <strong>{format!("Screen {}{}", i + 1, if d.primary { " (main)" } else { "" })}</strong>
                                <small>{format!("{} × {} at {}%, starts at {}, {}", d.width, d.height, d.scale_percent, d.x, d.y)}</small>
                            </div>
                            <span class="status">{d.status}</span>
                        </div>
                    }).collect_view().into_any()
                })}
            </div>

            <div class="only" class:off=move || !ui.snapshot.get().platform.zoom>
                <div class="group">
                    <h2>"Zoom diagnostics"</h2>
                    <p>"Numbers appear while the zoom window is on screen. The live preview on the Zoom page keeps it there."</p>
                    <div class="facts">
                        {move || facts().into_iter().map(|(name, value)| view! { <div><small>{name}</small><strong>{value}</strong></div> }).collect_view()}
                    </div>
                    <p>{move || status.get().and_then(|s| s.error).unwrap_or_default()}</p>
                </div>
            </div>

            <div class="group">
                <h2>"Report"</h2>
                <p>"Screens and zoom numbers only: no names, paths, games or screen content. Nothing is sent anywhere."</p>
                <div class="line">
                    <span>"Diagnostics report"</span>
                    <button class="ghost" on:click=preview>"Preview report"</button>
                </div>
            </div>

            <div class="group">
                <h2>"Full screen games"</h2>
                <p>"Borderless or Windowed Fullscreen works best. A game in exclusive full screen can cover the crosshair and the zoom, and no app can prevent that without changing the game. If that happens, pick Borderless in the game's video settings, and leave Windows' fullscreen optimizations switched on for it."</p>
                <p>"Minecraft Java 26.3 and newer: switch Exclusive Fullscreen off in its video settings. A game that only runs in a window can be made borderless on the Games page. Running this app as administrator only matters when the game itself runs as administrator."</p>
            </div>

            <div class="group">
                <h2>"The game's own crosshair"</h2>
                <p>"This app never changes a game, reads its memory or gets around anti-cheat. Turn a built-in crosshair off in the game itself, where the game allows it."</p>
                <div class="line guide">
                    <div>
                        <strong>"Counter-Strike 2"</strong>
                        <small>"Use Settings, then Crosshair, for the built-in one. No switch to hide it was verified in the source reviewed."</small>
                    </div>
                    <button class="ghost" on:click=move |_| guide("cs2")>"Update notes"</button>
                </div>
                <div class="line guide">
                    <div>
                        <strong>"VALORANT"</strong>
                        <small>"Riot's patch notes describe a Disable Crosshair switch under Settings, then Crosshair."</small>
                    </div>
                    <button class="ghost" on:click=move |_| guide("valorant")>"Patch notes"</button>
                </div>
                <p>"Checked on 5 October 2026. The VALORANT note is from patch 1.07 (2020), so look in the current menu."</p>
            </div>

            {move || report.get().map(|text| view! {
                <div class="scrim" on:click=move |_| report.set(None)>
                    <div class="dialog license" role="dialog" aria-label="Diagnostics report" on:click=|e| e.stop_propagation()>
                        <h2>"Diagnostics report"</h2>
                        <pre>{text}</pre>
                        <div class="row end">
                            <button class="ghost" on:click=move |_| report.set(None)>"Close"</button>
                            <button class="primary" on:click=export>"Save to a file"</button>
                        </div>
                    </div>
                </div>
            })}
        </section>
    }
}
