use crate::state::Ui;
use cc_core::{svg, Style};
use leptos::prelude::*;

/// Draws a crosshair with the same geometry the overlay uses.
/// `min_span` is how many screen pixels the box shows at least, so small shapes are not blown up.
pub fn art(style: &Style, min_span: u32) -> impl IntoView {
    let span = style.canvas_size().max(min_span) as f32;
    let view_box = format!("{} {} {span} {span}", -span / 2.0, -span / 2.0);
    let body = svg::body(style);
    view! { <svg class="art" viewBox=view_box inner_html=body aria-hidden="true"></svg> }
}

#[component]
pub fn Reticle(id: Signal<String>) -> impl IntoView {
    let ui = expect_context::<Ui>();
    move || ui.definition(&id.get()).map(|d| art(&d.style, 28))
}

#[component]
pub fn Switch(
    label: &'static str,
    #[prop(into)] checked: Signal<bool>,
    on_change: impl Fn(bool) + 'static,
) -> impl IntoView {
    view! {
        <button
            class="switch"
            role="switch"
            aria-checked=move || checked.get().to_string()
            aria-label=label
            on:click=move |_| on_change(!checked.get())
        >
            <span></span>
        </button>
    }
}

/// A row of mutually exclusive choices with a sliding highlight.
#[component]
pub fn Segmented(
    label: &'static str,
    options: &'static [&'static str],
    #[prop(into)] selected: Signal<usize>,
    on_pick: impl Fn(usize) + Copy + 'static,
) -> impl IntoView {
    view! {
        <div class="seg" role="radiogroup" aria-label=label style=format!("--n:{}", options.len())>
            <span class="seg-mark" style:transform=move || format!("translateX({}%)", selected.get() * 100)></span>
            {options.iter().enumerate().map(|(i, text)| view! {
                <button role="radio" aria-checked=move || (selected.get() == i).to_string() on:click=move |_| on_pick(i)>
                    {*text}
                </button>
            }).collect_view()}
        </div>
    }
}

/// A button that records the next key. Shows "None" while no key is set.
#[component]
pub fn KeyButton(
    label: &'static str,
    #[prop(into)] value: Signal<String>,
    on_pick: impl Fn(String) + 'static,
) -> impl IntoView {
    let waiting = RwSignal::new(false);
    view! {
        <button class="hotkey" aria-label=label class:recording=move || waiting.get()
            on:click=move |_| waiting.set(true)
            on:blur=move |_| waiting.set(false)
            on:keydown=move |e| {
                if !waiting.get() { return }
                e.prevent_default();
                e.stop_propagation();
                if e.key() == "Escape" { waiting.set(false); return }
                let Some(text) = crate::settings_page::combo_or_plain(&e) else { return };
                waiting.set(false);
                on_pick(text);
            }>
            {move || if waiting.get() { "Press a key".to_string() }
                else if value.with(String::is_empty) { "None".to_string() }
                else { value.get().replace('+', " ") }}
        </button>
    }
}

#[component]
pub fn Icon(name: &'static str) -> impl IntoView {
    let path = match name {
        "grid" => "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z",
        "pen" => "M4 20l4-1L19 8l-3-3L5 16zM14 7l3 3",
        "pad" => "M7 8h10a4 4 0 014 4v2a3 3 0 01-5 2l-2-2h-4l-2 2a3 3 0 01-5-2v-2a4 4 0 014-4zM8 10v4M6 12h4M16 11h.1M18 13h.1",
        "sliders" => "M4 7h9M17 7h3M4 17h3M11 17h9M15 4v6M9 14v6",
        "search" => "M11 4a7 7 0 110 14 7 7 0 010-14zM20 20l-4-4",
        "star" => "M12 4l2.400 5 5.500.700-4 3.800 1 5.500-4.900-2.700L7.100 19l1-5.500-4-3.800 5.500-.700z",
        "close" => "M6 6l12 12M18 6L6 18",
        "undo" => "M9 7L4 12l5 5M4 12h10a6 6 0 016 6",
        "redo" => "M15 7l5 5-5 5M20 12H10a6 6 0 00-6 6",
        "trash" => "M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13",
        "export" => "M12 15V4M8 8l4-4 4 4M5 14v6h14v-6",
        "import" => "M12 4v11M8 11l4 4 4-4M5 14v6h14v-6",
        "gauge" => "M4 18a8 8 0 1116 0zM12 18l4-5",
        "eye" => "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 9a3 3 0 110 6 3 3 0 010-6z",
        "eye-off" => "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM4 4l16 16",
        _ => "",
    };
    view! {
        <svg class="ico" viewBox="0 0 24 24" aria-hidden="true"><path d=path></path></svg>
    }
}
