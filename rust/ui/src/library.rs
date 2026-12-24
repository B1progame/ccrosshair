use crate::ipc;
use crate::state::Ui;
use crate::widgets::{art, Icon, Segmented};
use cc_core::{Definition, Style};
use leptos::prelude::*;

const FILTERS: [&str; 5] = ["All", "Favorites", "Mine", "Recent", "Animated"];
const MOTION: &[&str] = &["Still", "Pulse", "Breathe", "Spin", "Rainbow"];
const BACKDROPS: &[&str] = &["Dark", "Light", "Scene"];

#[component]
pub fn Library() -> impl IntoView {
    let ui = expect_context::<Ui>();
    let filter = RwSignal::new(0usize);
    let query = RwSignal::new(String::new());
    let picked = RwSignal::new(Vec::<String>::new());
    let focus = RwSignal::new(ui.snapshot.get_untracked().active_style_id);
    // Follow the live crosshair until the user looks at another one.
    // A memo only fires when the live crosshair itself changes, not on every setting.
    let live = Memo::new(move |_| ui.snapshot.get().active_style_id);
    Effect::new(move |_| focus.set(live.get()));

    let shown = Memo::new(move |_| {
        let q = query.get().to_lowercase();
        let f = filter.get();
        let s = ui.snapshot.get().settings;
        ui.library.with(|list| {
            let matches = |d: &&Definition| {
                q.is_empty()
                    || d.style.display_name.to_lowercase().contains(&q)
                    || d.family.to_lowercase().contains(&q)
                    || d.tags.iter().any(|t| t.to_lowercase().contains(&q))
            };
            let out: Vec<Definition> = match f {
                3 => s
                    .recent_style_ids
                    .iter()
                    .filter_map(|id| list.iter().find(|d| d.id() == id))
                    .filter(matches)
                    .cloned()
                    .collect(),
                _ => list
                    .iter()
                    .filter(|d| match f {
                        1 => s.favorite_style_ids.iter().any(|id| id == d.id()),
                        2 => d.source_type != "builtin" && !d.source_type.is_empty(),
                        4 => !d.style.animation.is_none(),
                        _ => true,
                    })
                    .filter(matches)
                    .cloned()
                    .collect(),
            };
            out
        })
    });

    let paste = RwSignal::new(false);
    let code = RwSignal::new(String::new());
    let random = move |_| {
        let list = shown.get_untracked();
        if list.is_empty() {
            return;
        }
        let index = (js_sys::Math::random() * list.len() as f64) as usize;
        let id = list[index.min(list.len() - 1)].id().to_string();
        focus.set(id.clone());
        ui.select(id);
    };
    let add_code = move |_| match cc_core::share::decode(&code.get()) {
        Some(mut style) => {
            if style.display_name.is_empty() {
                style.display_name = "Shared crosshair".into();
            }
            paste.set(false);
            code.set(String::new());
            ui.save_variant(Definition {
                style,
                family: "Shared".into(),
                description: "Added from a share code.".into(),
                ..Definition::default()
            });
        }
        None => ui.error("That is not a crosshair code."),
    };

    view! {
        <section class="page library">
            <aside class="filters">
                {FILTERS.iter().enumerate().map(|(i, name)| view! {
                    <button class:on=move || filter.get() == i on:click=move |_| filter.set(i)>{*name}</button>
                }).collect_view()}
                <button class="ghost bottom" on:click=move |_| paste.set(true)><Icon name="pen"/>"Add code"</button>
                <button class="ghost" on:click=move |_| ui.import()><Icon name="import"/>"Import"</button>
            </aside>
            <div class="browse">
                <div class="toolbar">
                    <input type="search" placeholder="Filter by name, family or tag" aria-label="Filter crosshairs"
                        on:input=move |e| query.set(event_target_value(&e))/>
                    <span class="count">{move || format!("{} crosshairs", shown.get().len())}</span>
                    <button class="ghost" on:click=random>"Surprise me"</button>
                </div>
                <Show when=move || shown.get().is_empty()>
                    <p class="empty">{move || match filter.get() {
                        1 => "No favorites yet. Open a crosshair and press the star.",
                        2 => "Nothing of yours yet. Create one, tune a built-in, or import a file.",
                        3 => "Crosshairs you use show up here.",
                        _ => "No crosshair matches that filter.",
                    }}</p>
                </Show>
                <div class="grid">
                    <For each=move || shown.get().into_iter().enumerate()
                        key=|(_, d)| (d.id().to_string(), d.style.color_rgba)
                        children=move |(index, def)| {
                            let id = def.id().to_string();
                            let [a, b, c, d] = [id.clone(), id.clone(), id.clone(), id.clone()];
                            view! {
                                <button
                                    class="card"
                                    // Only the first screenful is staggered in.
                                    style=(index < 18).then(|| format!("animation-delay:{}ms", index * 16))
                                    class:enter=index < 18
                                    class:on=move || focus.get() == a
                                    class:live=move || ui.snapshot.get().active_style_id == b
                                    class:picked=move || picked.get().contains(&c)
                                    on:dblclick=move |_| ui.select(d.clone())
                                    on:click=move |e| {
                                        let id = id.clone();
                                        if e.ctrl_key() {
                                            picked.update(|p| match p.iter().position(|x| *x == id) {
                                                Some(i) => { p.remove(i); }
                                                None => p.push(id),
                                            });
                                        } else {
                                            ipc::transition(move || focus.set(id));
                                        }
                                    }
                                >
                                    {art(&def.style, 28)}
                                    <span>{def.style.display_name.clone()}</span>
                                </button>
                            }
                        }/>
                </div>
                <Show when=move || !picked.get().is_empty()>
                    <div class="actionbar">
                        <span>{move || format!("{} selected", picked.get().len())}</span>
                        <button on:click=move |_| ui.export(picked.get())><Icon name="export"/>"Export"</button>
                        <button class="ghost" on:click=move |_| picked.set(Vec::new())>"Clear"</button>
                    </div>
                </Show>
            </div>
            {move || ui.definition(&focus.get()).map(|def| view! { <Inspector def/> })}
            <Show when=move || paste.get()>
                <div class="scrim" on:click=move |_| paste.set(false)>
                    <div class="dialog" role="dialog" aria-label="Add a share code" on:click=|e| e.stop_propagation()>
                        <h2>"Add a share code"</h2>
                        <textarea class="codebox" placeholder="CCX1." aria-label="Share code" prop:value=move || code.get()
                            on:input=move |e| code.set(event_target_value(&e))></textarea>
                        <div class="row">
                            <button class="ghost" on:click=move |_| paste.set(false)>"Cancel"</button>
                            <button class="primary" disabled=move || code.get().trim().is_empty() on:click=add_code>"Add"</button>
                        </div>
                    </div>
                </div>
            </Show>
        </section>
    }
}

#[component]
fn Inspector(def: Definition) -> impl IntoView {
    let ui = expect_context::<Ui>();
    let id = def.id().to_string();
    let original = def.style.clone();
    let draft = RwSignal::new(def.style.clone());
    let backdrop = RwSignal::new(0usize);
    let changed = Memo::new({
        let original = original.clone();
        move |_| draft.get() != original
    });
    let mine = matches!(def.source_type.as_str(), "custom" | "creator");
    let grid = def.style.shape == cc_core::Shape::CustomGrid;
    let favorite = {
        let id = id.clone();
        Memo::new(move |_| ui.snapshot.get().settings.favorite_style_ids.contains(&id))
    };
    let [use_id, fav_id, export_id, delete_id, live_id] =
        [id.clone(), id.clone(), id.clone(), id.clone(), id.clone()];
    let save = {
        let def = def.clone();
        move |_| {
            let mut copy = def.clone();
            copy.style = draft.get();
            copy.style.display_name = format!("{} (tuned)", def.style.display_name);
            copy.source_path = None;
            ui.save_variant(copy);
        }
    };

    let slider = move |label: &'static str, min: i32, max: i32, get: fn(&Style) -> i32, set: fn(&mut Style, i32)| {
        view! {
            <label class="slider">
                <span>{label}</span>
                <input type="range" min=min max=max prop:value=move || draft.with(get)
                    on:input=move |e| if let Ok(v) = event_target_value(&e).parse() { draft.update(|s| set(s, v)) }/>
                <output>{move || draft.with(get)}</output>
            </label>
        }
    };

    view! {
        <aside class="inspector">
            <div class=move || format!("stage bg{}", backdrop.get())>
                {move || art(&draft.get(), 44)}
            </div>
            <Segmented label="Preview background" options=BACKDROPS selected=backdrop on_pick=move |i| backdrop.set(i)/>
            <div class="title">
                <div>
                    <h2>{def.style.display_name.clone()}</h2>
                    <p>{def.description.clone()}</p>
                </div>
                <button class="icon star" class:on=move || favorite.get() aria-pressed=move || favorite.get().to_string()
                    aria-label="Favorite" on:click=move |_| ui.run("toggle_favorite", serde_json::json!({ "id": fav_id.clone() }))>
                    <Icon name="star"/>
                </button>
            </div>
            <button class="primary" disabled=move || ui.snapshot.get().active_style_id == live_id
                on:click=move |_| ui.select(use_id.clone())>"Use this crosshair"</button>

            <div class="motion">
                <Segmented label="Animation" options=MOTION
                    selected=Signal::derive(move || draft.with(|s| s.animation as usize))
                    on_pick=move |i| draft.update(|s| s.animation = cc_core::Animation::ALL[i])/>
            </div>
            <div class="tune">
                <label class="slider">
                    <span>"Color"</span>
                    <input type="color"
                        prop:value=move || draft.with(|s| format!("#{:02x}{:02x}{:02x}", s.color_rgba[0], s.color_rgba[1], s.color_rgba[2]))
                        on:input=move |e| if let Some(rgb) = hex(&event_target_value(&e)) {
                            draft.update(|s| s.color_rgba = [rgb[0], rgb[1], rgb[2], s.color_rgba[3]])
                        }/>
                </label>
                {(!grid).then(|| view! {
                    {slider("Length", 0, 40, |s| s.arm_length, |s, v| s.arm_length = v)}
                    {slider("Gap", 0, 40, |s| s.gap, |s, v| s.gap = v)}
                    {slider("Thickness", 1, 14, |s| s.thickness, |s, v| s.thickness = v)}
                    {slider("Ring", 1, 60, |s| s.circle_radius, |s, v| s.circle_radius = v)}
                    {slider("Dot", 1, 16, |s| s.center_dot_size, |s, v| s.center_dot_size = v)}
                    <label class="check"><input type="checkbox" prop:checked=move || draft.with(|s| s.center_dot)
                        on:change=move |e| draft.update(|s| s.center_dot = event_target_checked(&e))/>"Center dot"</label>
                    <label class="check"><input type="checkbox" prop:checked=move || draft.with(|s| s.t_style)
                        on:change=move |e| draft.update(|s| s.t_style = event_target_checked(&e))/>"T shape"</label>
                    <label class="check"><input type="checkbox" prop:checked=move || draft.with(|s| s.outline_enabled)
                        on:change=move |e| draft.update(|s| s.outline_enabled = event_target_checked(&e))/>"Outline"</label>
                    {slider("Edge width", 0, 6, |s| s.outline_thickness, |s, v| s.outline_thickness = v)}
                })}
                {slider("Rotate", 0, 180, |s| s.rotation_degrees as i32, |s, v| s.rotation_degrees = v as f32)}
                {slider("Opacity", 20, 255, |s| s.color_rgba[3] as i32, |s, v| s.color_rgba[3] = v.clamp(0, 255) as u8)}
            </div>
            <Show when=move || changed.get()>
                <div class="row">
                    <button class="primary" on:click=save.clone()>"Save as new"</button>
                    <button class="ghost" on:click={let original = original.clone(); move |_| draft.set(original.clone())}>"Revert"</button>
                </div>
            </Show>
            <div class="row">
                <button class="ghost" on:click=move |_| {
                    let text = cc_core::share::encode(&draft.get_untracked());
                    ui.copy(text);
                }>"Copy code"</button>
                <button class="ghost" on:click=move |_| ui.export(vec![export_id.clone()])><Icon name="export"/>"Export"</button>
                {mine.then(|| view! {
                    <button class="ghost danger" on:click=move |_| ui.delete(delete_id.clone())><Icon name="trash"/>"Delete"</button>
                })}
            </div>
        </aside>
    }
}

pub fn hex(text: &str) -> Option<[u8; 3]> {
    let h = text.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([p(0)?, p(2)?, p(4)?])
}
