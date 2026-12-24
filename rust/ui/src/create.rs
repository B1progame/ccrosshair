use crate::library::hex;
use crate::state::Ui;
use crate::widgets::{art, Icon};
use cc_core::{Definition, Shape, Style};
use leptos::prelude::*;
use std::collections::BTreeSet;
use wasm_bindgen::JsCast;

const N: i32 = 32;
type Cells = BTreeSet<(i32, i32)>;

#[derive(Clone, Default)]
struct Board {
    cells: Cells,
    past: Vec<Cells>,
    future: Vec<Cells>,
}

impl Board {
    fn checkpoint(&mut self) {
        self.past.push(self.cells.clone());
        if self.past.len() > 100 {
            self.past.remove(0);
        }
        self.future.clear();
    }

    fn undo(&mut self) {
        if let Some(c) = self.past.pop() {
            self.future.push(std::mem::replace(&mut self.cells, c));
        }
    }

    fn redo(&mut self) {
        if let Some(c) = self.future.pop() {
            self.past.push(std::mem::replace(&mut self.cells, c));
        }
    }
}

#[component]
pub fn Create() -> impl IntoView {
    let ui = expect_context::<Ui>();
    let board = RwSignal::new(Board::default());
    let mirror = RwSignal::new(true);
    let color = RwSignal::new("#67d4ae".to_string());
    let name = RwSignal::new("My crosshair".to_string());
    // None while the pointer is up, otherwise whether this stroke paints or erases.
    let stroke = StoredValue::new(None::<bool>);

    let paint = move |ev: &web_sys::PointerEvent, on: bool| {
        let Some(el) = ev.current_target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) else { return };
        let r = el.get_bounding_client_rect();
        let x = ((ev.client_x() as f64 - r.left()) / r.width() * N as f64).floor() as i32;
        let y = ((ev.client_y() as f64 - r.top()) / r.height() * N as f64).floor() as i32;
        if !(0..N).contains(&x) || !(0..N).contains(&y) {
            return;
        }
        let m = N - 1;
        let spots = if mirror.get_untracked() {
            vec![(x, y), (m - x, y), (x, m - y), (m - x, m - y)]
        } else {
            vec![(x, y)]
        };
        board.update(|b| {
            for s in spots {
                if on {
                    b.cells.insert(s);
                } else {
                    b.cells.remove(&s);
                }
            }
        });
    };

    let style = Memo::new(move |_| {
        let [r, g, b] = hex(&color.get()).unwrap_or([255; 3]);
        Style {
            display_name: name.get(),
            shape: Shape::CustomGrid,
            color_rgba: [r, g, b, 255],
            center_dot: false,
            custom_grid_size: N,
            custom_filled_cells: board.with(|b| b.cells.iter().map(|&(x, y)| [x, y]).collect()),
            custom_cell_size: 1,
            ..Style::default()
        }
    });
    let empty = Memo::new(move |_| board.with(|b| b.cells.is_empty()));
    let save = move |_| {
        ui.save_variant(Definition {
            style: style.get(),
            family: "Creator Grid".into(),
            description: "Made in the creator.".into(),
            tags: vec!["creator".into()],
            ..Definition::default()
        })
    };

    view! {
        <section class="page create">
            <div class="board-wrap">
                <svg class="board" viewBox=format!("0 0 {N} {N}") role="img" aria-label="Drawing grid. Left button paints, right button erases."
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
                    <rect width=N height=N fill="url(#cell)"></rect>
                    <path class="axis" d=format!("M{0} 0V{N}M0 {0}H{N}", N / 2)></path>
                    <path fill=move || color.get() d=move || board.with(|b| {
                        b.cells.iter().map(|(x, y)| format!("M{x} {y}h1v1h-1z")).collect::<String>()
                    })></path>
                </svg>
            </div>
            <aside class="inspector">
                <div class="stage bg0">{move || art(&style.get(), 184)}</div>
                <p class="hint">"True size. Left button paints, right button erases."</p>
                <label class="field">"Name"<input prop:value=move || name.get() maxlength="48"
                    on:input=move |e| name.set(event_target_value(&e))/></label>
                <label class="slider"><span>"Color"</span><input type="color" prop:value=move || color.get()
                    on:input=move |e| color.set(event_target_value(&e))/></label>
                <label class="check"><input type="checkbox" prop:checked=move || mirror.get()
                    on:change=move |e| mirror.set(event_target_checked(&e))/>"Mirror in all four corners"</label>
                <div class="row">
                    <button class="ghost" disabled=move || board.with(|b| b.past.is_empty()) on:click=move |_| board.update(Board::undo)><Icon name="undo"/>"Undo"</button>
                    <button class="ghost" disabled=move || board.with(|b| b.future.is_empty()) on:click=move |_| board.update(Board::redo)><Icon name="redo"/>"Redo"</button>
                    <button class="ghost" disabled=move || empty.get()
                        on:click=move |_| board.update(|b| { b.checkpoint(); b.cells.clear() })>"Clear"</button>
                </div>
                <button class="primary" disabled=move || empty.get() || name.get().trim().is_empty() on:click=save>"Save and use"</button>
            </aside>
        </section>
    }
}
