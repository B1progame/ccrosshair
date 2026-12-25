//! Tags and collections of one crosshair, the compare view and the duplicate finder.

use crate::state::Ui;
use crate::widgets::{art, Icon, Reticle, Segmented};
use cc_core::organize::{self, MAX_TAG_LENGTH};
use leptos::prelude::*;
use serde_json::json;

pub const MAX_COMPARE: usize = 4;
const BACKDROPS: &[&str] = &["Dark", "Light", "Scene"];

/// The folded "Tags and collections" part of the inspector.
#[component]
pub fn Organize(id: String) -> impl IntoView {
    let ui = expect_context::<Ui>();
    let id = StoredValue::new(id);
    let text = RwSignal::new(String::new());
    let tags = Memo::new(move |_| {
        organize::tags(&ui.snapshot.get().settings).remove(&id.get_value()).unwrap_or_default()
    });
    let save = move |list: Vec<String>| ui.run("set_tags", json!({ "id": id.get_value(), "tags": list }));
    view! {
        <details class="organize">
            <summary>"Tags and collections"</summary>
            <div class="chips">
                {move || tags.get().into_iter().map(|tag| {
                    let gone = tag.clone();
                    let label = format!("Remove tag {tag}");
                    view! {
                        <button class="chip" aria-label=label title="Remove tag"
                            on:click=move |_| save(tags.get_untracked().into_iter().filter(|t| *t != gone).collect())>
                            <span>{tag}</span><Icon name="close"/>
                        </button>
                    }
                }).collect_view()}
            </div>
            <input placeholder="Add a tag, then Enter" aria-label="Add a tag" maxlength=MAX_TAG_LENGTH.to_string()
                prop:value=move || text.get()
                on:input=move |e| text.set(event_target_value(&e))
                on:keydown=move |e| if e.key() == "Enter" {
                    let mut list = tags.get_untracked();
                    list.push(text.get_untracked());
                    text.set(String::new());
                    save(list);
                }/>
            {move || organize::collections(&ui.snapshot.get().settings).into_iter().map(|c| {
                let inside = c.style_ids.contains(&id.get_value());
                let collection = c.id.clone();
                view! {
                    <label class="check"><input type="checkbox" prop:checked=inside on:change=move |e| {
                        let add = event_target_checked(&e);
                        ui.run("collection_members", json!({ "id": collection.clone(), "styles": [id.get_value()], "add": add }))
                    }/>{c.name}</label>
                }
            }).collect_view()}
        </details>
    }
}

/// Two to four crosshairs side by side, all drawn at the same scale.
#[component]
pub fn Compare(ids: Vec<String>, on_close: Callback<()>) -> impl IntoView {
    let ui = expect_context::<Ui>();
    let backdrop = RwSignal::new(0usize);
    let shown: Vec<_> = ids.iter().take(MAX_COMPARE).filter_map(|id| ui.definition(id)).collect();
    // One common span keeps the sizes honest.
    let span = shown.iter().map(|d| d.style.canvas_size()).max().unwrap_or(44).max(44);
    let columns = shown.len().max(1);
    view! {
        <div class="scrim" on:click=move |_| on_close.run(())>
            <div class="dialog compare" role="dialog" aria-label="Compare crosshairs" on:click=|e| e.stop_propagation()>
                <div class="row between">
                    <h2>"Compare"</h2>
                    <Segmented label="Background" options=BACKDROPS selected=backdrop on_pick=move |i| backdrop.set(i)/>
                </div>
                <div class="tiles" style=format!("--n:{columns}")>
                    {shown.into_iter().map(|def| {
                        let s = def.style.clone();
                        let id = def.id().to_string();
                        let live = id.clone();
                        let facts = [
                            ("Shape", format!("{:?}", s.shape)),
                            ("Length", s.arm_length.to_string()),
                            ("Gap", s.gap.to_string()),
                            ("Thickness", s.thickness.to_string()),
                            ("Dot", if s.center_dot { s.center_dot_size.to_string() } else { "Off".into() }),
                            ("Outline", if s.outline_enabled { s.outline_thickness.to_string() } else { "Off".into() }),
                        ];
                        view! {
                            <article>
                                <div class=move || format!("stage bg{}", backdrop.get())>{art(&s, span)}</div>
                                <strong>{def.style.display_name.clone()}</strong>
                                <small>{def.family.clone()}</small>
                                <dl>{facts.into_iter().map(|(k, v)| view! { <dt>{k}</dt><dd>{v}</dd> }).collect_view()}</dl>
                                <button class="primary" disabled=move || ui.snapshot.get().active_style_id == live
                                    on:click=move |_| ui.select(id.clone())>"Use"</button>
                            </article>
                        }
                    }).collect_view()}
                </div>
                <div class="row end"><button class="ghost" on:click=move |_| on_close.run(())>"Close"</button></div>
            </div>
        </div>
    }
}

/// Crosshairs that draw the same shape.
#[component]
pub fn Duplicates(on_compare: Callback<Vec<String>>, on_select: Callback<Vec<String>>, on_close: Callback<()>) -> impl IntoView {
    let ui = expect_context::<Ui>();
    let groups = ui.library.with_untracked(|l| organize::duplicates(l));
    let none = groups.is_empty();
    let count = groups.len();
    view! {
        <div class="scrim" on:click=move |_| on_close.run(())>
            <div class="dialog wide" role="dialog" aria-label="Duplicates" on:click=|e| e.stop_propagation()>
                <div>
                    <h2>"Same shape"</h2>
                    <p>{if none { "No two crosshairs draw the same shape.".to_string() }
                        else { format!("{count} groups differ only in color or outline. Nothing is deleted here.") }}</p>
                </div>
                <div class="scroll">
                    {groups.into_iter().map(|group| {
                        let names = group.iter().map(|id| ui.name_of(id)).collect::<Vec<_>>().join(", ");
                        let [a, b] = [group.clone(), group.clone()];
                        view! {
                            <div class="dupe">
                                <div class="minis">
                                    {group.iter().take(MAX_COMPARE).map(|id| view! { <span class="mini"><Reticle id=Signal::stored(id.clone())/></span> }).collect_view()}
                                </div>
                                <span class="names" title=names.clone()>{names.clone()}</span>
                                <button class="ghost" on:click=move |_| on_compare.run(a.clone())>"Compare"</button>
                                <button class="ghost" on:click=move |_| on_select.run(b.clone())>"Select"</button>
                            </div>
                        }
                    }).collect_view()}
                </div>
                <div class="row end"><button class="ghost" on:click=move |_| on_close.run(())>"Close"</button></div>
            </div>
        </div>
    }
}
