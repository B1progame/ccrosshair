use crate::library::hex;
use crate::state::Ui;
use crate::widgets::{art, Icon};
use cc_core::creator::{primitive_cells, Drawing, Layer, MAX_LAYERS, PRIMITIVES};
use cc_core::Shape;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

#[derive(Clone)]
struct Board {
    drawing: Drawing,
    /// ID of the layer the mouse paints on.
    active: String,
    past: Vec<Vec<Layer>>,
    future: Vec<Vec<Layer>>,
}

impl Board {
    fn open(drawing: Drawing) -> Self {
        // The topmost layer that can be seen.
        let top = drawing.layers.iter().rfind(|l| l.visible).or(drawing.layers.last());
        let active = top.map(|l| l.id.clone()).unwrap_or_default();
        Self { drawing, active, past: Vec::new(), future: Vec::new() }
    }

    fn checkpoint(&mut self) {
        self.past.push(self.drawing.layers.clone());
        if self.past.len() > 100 {
            self.past.remove(0);
        }
        self.future.clear();
    }

    fn undo(&mut self) {
        if let Some(layers) = self.past.pop() {
            self.future.push(std::mem::replace(&mut self.drawing.layers, layers));
        }
    }

    fn redo(&mut self) {
        if let Some(layers) = self.future.pop() {
            self.past.push(std::mem::replace(&mut self.drawing.layers, layers));
        }
    }

    fn layer(&mut self) -> Option<&mut Layer> {
        let index = self.drawing.layers.iter().position(|l| l.id == self.active).unwrap_or(0);
        self.drawing.layers.get_mut(index)
    }
}

fn title(kind: &str) -> String {
    let mut name = if kind == "draw" { "Empty".to_string() } else { kind.to_string() };
    name[..1].make_ascii_uppercase();
    name
}

#[component]
pub fn Create() -> impl IntoView {
    let ui = expect_context::<Ui>();
    // What was on the board when the page was left comes back.
    let board = RwSignal::new(Board::open(ui.kept_drawing.get_value().unwrap_or_else(Drawing::blank)));
    on_cleanup(move || {
        if let Some(drawing) = board.try_with_untracked(|b| b.drawing.clone()) {
            ui.kept_drawing.set_value(Some(drawing));
        }
    });
    // A drawing asked for from the library or the list below.
    Effect::new(move |_| {
        if let Some(drawing) = ui.open_request.get() {
            ui.open_request.set(None);
            board.set(Board::open(drawing));
        }
    });
    let mirror = RwSignal::new(true);
    // None while the pointer is up, otherwise whether this stroke paints or erases.
    let stroke = StoredValue::new(None::<bool>);

    let size = Memo::new(move |_| board.with(|b| b.drawing.grid_size));
    let paint = move |ev: &web_sys::PointerEvent, on: bool| {
        let Some(el) = ev.current_target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) else { return };
        let r = el.get_bounding_client_rect();
        let n = size.get_untracked();
        let x = ((ev.client_x() as f64 - r.left()) / r.width() * n as f64).floor() as i32;
        let y = ((ev.client_y() as f64 - r.top()) / r.height() * n as f64).floor() as i32;
        if !(0..n).contains(&x) || !(0..n).contains(&y) {
            return;
        }
        let m = n - 1;
        let spots = if mirror.get_untracked() {
            vec![[x, y], [m - x, y], [x, m - y], [m - x, m - y]]
        } else {
            vec![[x, y]]
        };
        board.update(|b| {
            if let Some(layer) = b.layer() {
                layer.visible |= on;
                for spot in spots {
                    let found = layer.filled_cells.iter().position(|c| *c == spot);
                    match (found, on) {
                        (None, true) => layer.filled_cells.push(spot),
                        (Some(i), false) => {
                            layer.filled_cells.remove(i);
                        }
                        _ => {}
                    }
                }
            }
        });
    };

    let color = Memo::new(move |_| board.with(|b| b.drawing.color_hex.to_lowercase()));
    let name = Memo::new(move |_| board.with(|b| b.drawing.name.clone()));
    let style = Memo::new(move |_| board.with(|b| b.drawing.style()));
    let empty = Memo::new(move |_| style.with(|s| s.custom_filled_cells.is_empty()));
    let save = move |_: leptos::ev::MouseEvent| {
        let mut drawing = board.with_untracked(|b| b.drawing.clone());
        let now = String::from(js_sys::Date::new_0().to_iso_string());
        if drawing.created_at.is_empty() {
            drawing.created_at = now.clone();
        }
        drawing.updated_at = now;
        drawing.normalize();
        ui.save_drawing(drawing, move |id| {
            let _ = board.try_update(|b| b.drawing.style_id = id);
        });
    };
    let add_layer = move |e: leptos::ev::Event| {
        let kind = event_target_value(&e);
        // Back to the label, so the same kind can be added again.
        if let Some(select) = e.target().and_then(|t| t.dyn_into::<web_sys::HtmlSelectElement>().ok()) {
            select.set_value("");
        }
        if kind.is_empty() {
            return;
        }
        board.update(|b| {
            b.checkpoint();
            let layer = Layer {
                id: format!("layer-{}", js_sys::Date::now() as u64),
                name: format!("{} {}", if kind == "draw" { "Layer".into() } else { title(&kind) }, b.drawing.layers.len() + 1),
                filled_cells: primitive_cells(&kind, b.drawing.grid_size),
                primitive: kind.clone(),
                visible: true,
            };
            b.active = layer.id.clone();
            b.drawing.layers.push(layer);
        });
    };
    // Own crosshairs drawn on a grid can be opened again.
    let drawings = Memo::new(move |_| {
        ui.library.with(|l| {
            l.iter()
                .filter(|d| d.source_type != "builtin" && d.style.shape == Shape::CustomGrid)
                .map(|d| (d.id().to_string(), d.style.display_name.clone()))
                .collect::<Vec<_>>()
        })
    });

    view! {
        <section class="page create">
            <div class="board-wrap">
                <svg class="board" viewBox=move || format!("0 0 {0} {0}", size.get()) role="img" aria-label="Drawing grid. Left button paints, right button erases."
                    on:contextmenu=|e| e.prevent_default()
                    on:pointerdown=move |e| {
                        let on = e.button() != 2;
                        stroke.set_value(Some(on));
                        board.update(Board::checkpoint);
                        paint(&e, on);
                    }
                    on:pointermove=move |e| if let Some(on) = stroke.get_value() {
                        if e.buttons() == 0 { stroke.set_value(None) } else { paint(&e, on) }
                    }
                    on:pointerup=move |_| stroke.set_value(None)>
                    <defs>
                        <pattern id="cell" width="1" height="1" patternUnits="userSpaceOnUse">
                            <path d="M1 0H0V1" class="gridline"></path>
                        </pattern>
                    </defs>
                    <rect width=move || size.get() height=move || size.get() fill="url(#cell)"></rect>
                    <path class="axis" d=move || { let n = size.get(); format!("M{0} 0V{n}M0 {0}H{n}", n / 2) }></path>
                    <path fill=move || color.get() d=move || style.with(|s| {
                        s.custom_filled_cells.iter().map(|[x, y]| format!("M{x} {y}h1v1h-1z")).collect::<String>()
                    })></path>
                </svg>
            </div>
            <aside class="inspector">
                <div class="row">
                    <select class="grow" aria-label="Open a drawing" on:change=move |e| {
                        let id = event_target_value(&e);
                        if !id.is_empty() { ui.open_drawing(id) }
                    }>
                        <option value="" selected=true>"Open a drawing"</option>
                        {move || {
                            let open = board.with(|b| b.drawing.style_id.clone());
                            drawings.get().into_iter().map(|(id, name)| view! {
                                <option value=id.clone() selected=id == open>{name}</option>
                            }).collect_view()
                        }}
                    </select>
                    <button class="ghost" on:click=move |_| board.set(Board::open(Drawing::blank()))>"New"</button>
                </div>
                <div class="stage bg0">{move || art(&style.get(), 184)}</div>
                <p class="hint">"True size. Left button paints, right button erases."</p>
                <label class="field">"Name"<input prop:value=move || name.get() maxlength="48"
                    on:input=move |e| { let v = event_target_value(&e); board.update(|b| b.drawing.name = v) }/></label>
                <label class="slider"><span>"Color"</span><input type="color" prop:value=move || color.get()
                    on:input=move |e| {
                        let v = event_target_value(&e);
                        if hex(&v).is_some() { board.update(|b| b.drawing.color_hex = v.to_uppercase()) }
                    }/></label>
                <label class="check"><input type="checkbox" prop:checked=move || mirror.get()
                    on:change=move |e| mirror.set(event_target_checked(&e))/>"Mirror in all four corners"</label>

                <div class="layers" role="list" aria-label="Layers">
                    // The top layer is listed first.
                    {move || board.with(|b| b.drawing.layers.iter().rev()
                        .map(|l| (l.id.clone(), l.name.clone(), l.visible, l.id == b.active)).collect::<Vec<_>>())
                        .into_iter().map(|(id, name, visible, active)| {
                            let [pick, show, gone] = [id.clone(), id.clone(), id];
                            let toggle = if visible { "Hide layer" } else { "Show layer" };
                            view! {
                                <div class="layer" class:on=active role="listitem">
                                    <button class="icon" aria-label=toggle title=toggle on:click=move |_| board.update(|b| {
                                        b.checkpoint();
                                        if let Some(l) = b.drawing.layers.iter_mut().find(|l| l.id == show) { l.visible = !l.visible }
                                    })><Icon name={if visible { "eye" } else { "eye-off" }}/></button>
                                    <button class="pick" aria-pressed=active.to_string()
                                        on:click=move |_| board.update(|b| b.active = pick.clone())>{name}</button>
                                    <button class="icon" aria-label="Delete layer" title="Delete layer"
                                        disabled={move || board.with(|b| b.drawing.layers.len() < 2)}
                                        on:click=move |_| board.update(|b| {
                                            b.checkpoint();
                                            b.drawing.layers.retain(|l| l.id != gone);
                                            if let Some(top) = b.drawing.layers.last() { b.active = top.id.clone() }
                                        })><Icon name="trash"/></button>
                                </div>
                            }
                        }).collect_view()}
                </div>
                <select aria-label="Add a layer" disabled={move || board.with(|b| b.drawing.layers.len() >= MAX_LAYERS)}
                    on:change=add_layer>
                    <option value="">"Add a layer"</option>
                    {PRIMITIVES.map(|kind| view! { <option value=kind>{title(kind)}</option> })}
                </select>

                <div class="row">
                    <button class="ghost" disabled=move || board.with(|b| b.past.is_empty()) on:click=move |_| board.update(Board::undo)><Icon name="undo"/>"Undo"</button>
                    <button class="ghost" disabled=move || board.with(|b| b.future.is_empty()) on:click=move |_| board.update(Board::redo)><Icon name="redo"/>"Redo"</button>
                    <button class="ghost" disabled=move || empty.get()
                        on:click=move |_| board.update(|b| { b.checkpoint(); if let Some(l) = b.layer() { l.filled_cells.clear() } })>"Clear layer"</button>
                </div>
                <button class="primary" disabled=move || empty.get() || name.get().trim().is_empty() on:click=save>"Save and use"</button>
            </aside>
        </section>
    }
}
