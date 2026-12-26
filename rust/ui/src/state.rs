use crate::ipc;
use cc_core::api::{Borderless, Prefs, Snapshot};
use cc_core::creator::Drawing;
use cc_core::Definition;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Library,
    Create,
    Games,
    Zoom,
    Settings,
    Compat,
}

#[derive(Clone)]
pub struct Toast {
    pub text: String,
    pub error: bool,
    pub undo: Option<String>,
}

#[derive(Clone, Copy)]
pub struct Ui {
    pub page: RwSignal<Page>,
    pub snapshot: RwSignal<Snapshot>,
    pub library: RwSignal<Vec<Definition>>,
    pub toast: RwSignal<Option<Toast>>,
    pub palette: RwSignal<bool>,
    /// The creator board, kept while another page is open.
    pub kept_drawing: StoredValue<Option<Drawing>>,
    /// A drawing the creator should put on its board.
    pub open_request: RwSignal<Option<Drawing>>,
    pub borderless: RwSignal<Borderless>,
}

impl Ui {
    pub fn new() -> Self {
        Self {
            page: RwSignal::new(Page::Library),
            snapshot: RwSignal::new(Snapshot::default()),
            library: RwSignal::new(Vec::new()),
            toast: RwSignal::new(None),
            palette: RwSignal::new(false),
            kept_drawing: StoredValue::new(None),
            open_request: RwSignal::new(None),
            borderless: RwSignal::new(Borderless::default()),
        }
    }

    pub fn boot(self) {
        ipc::listen("state", move |json| {
            if let Ok(s) = serde_json::from_str(&json) {
                self.snapshot.set(s);
            }
        });
        ipc::listen("library", move |_| self.load_library());
        ipc::listen("borderless", move |json| {
            if let Ok(state) = serde_json::from_str(&json) {
                self.borderless.set(state);
            }
        });
        self.borderless_command("borderless_state", json!({}));
        self.run("get_snapshot", json!({}));
        self.load_library();
    }

    pub fn load_library(self) {
        spawn_local(async move {
            match ipc::call("get_library", json!({})).await {
                Ok(list) => self.library.set(list),
                Err(e) => self.error(e),
            }
        });
    }

    pub fn borderless_command(self, command: &'static str, args: Value) {
        spawn_local(async move {
            match ipc::call::<Borderless>(command, args).await {
                Ok(state) => self.borderless.set(state),
                Err(e) => self.error(e),
            }
        });
    }

    /// For commands that answer with a fresh snapshot.
    pub fn run(self, command: &'static str, args: Value) {
        spawn_local(async move {
            match ipc::call::<Snapshot>(command, args).await {
                Ok(s) => {
                    if let Some(w) = s.warnings.first() {
                        if self.snapshot.get_untracked().warnings != s.warnings {
                            self.error(w.clone());
                        }
                    }
                    self.snapshot.set(s);
                }
                Err(e) => self.error(e),
            }
        });
    }

    pub fn say(self, text: impl Into<String>) {
        self.show(Toast { text: text.into(), error: false, undo: None });
    }

    pub fn error(self, text: impl Into<String>) {
        self.show(Toast { text: text.into(), error: true, undo: None });
    }

    pub fn show(self, toast: Toast) {
        let text = toast.text.clone();
        let lasting = toast.error;
        self.toast.set(Some(toast));
        if !lasting {
            set_timeout(
                move || {
                    if self.toast.get_untracked().is_some_and(|t| t.text == text) {
                        self.toast.set(None);
                    }
                },
                std::time::Duration::from_secs(6),
            );
        }
    }

    pub fn copy(self, text: String) {
        let promise = window().navigator().clipboard().write_text(&text);
        spawn_local(async move {
            match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(_) => self.say("Code copied"),
                Err(_) => self.error("Windows refused the clipboard."),
            }
        });
    }

    pub fn set_overlay(self, on: bool) {
        self.run("set_overlay", json!({ "on": on }));
    }

    pub fn select(self, id: String) {
        self.run("select_style", json!({ "id": id }));
    }

    pub fn prefs(self, prefs: Prefs) {
        self.run("set_prefs", json!({ "prefs": prefs }));
    }

    pub fn delete(self, id: String) {
        spawn_local(async move {
            match ipc::call::<String>("delete_style", json!({ "id": id })).await {
                Ok(token) => self.show(Toast { text: "Crosshair deleted".into(), error: false, undo: Some(token) }),
                Err(e) => self.error(e),
            }
        });
    }

    pub fn restore(self, token: String) {
        self.toast.set(None);
        self.run("restore_style", json!({ "token": token }));
    }

    pub fn save_variant(self, definition: Definition) {
        spawn_local(async move {
            match ipc::call::<String>("save_variant", json!({ "definition": definition })).await {
                Ok(_) => self.say("Saved to your crosshairs"),
                Err(e) => self.error(e),
            }
        });
    }

    /// Opens a saved drawing in the creator.
    pub fn open_drawing(self, id: String) {
        spawn_local(async move {
            match ipc::call::<Drawing>("load_drawing", json!({ "id": id })).await {
                Ok(drawing) => {
                    self.open_request.set(Some(drawing));
                    self.page.set(Page::Create);
                }
                Err(e) => self.error(e),
            }
        });
    }

    pub fn save_drawing(self, drawing: Drawing, saved: impl FnOnce(String) + 'static) {
        spawn_local(async move {
            match ipc::call::<String>("save_drawing", json!({ "drawing": drawing })).await {
                Ok(id) => {
                    saved(id);
                    self.say("Saved to your crosshairs");
                }
                Err(e) => self.error(e),
            }
        });
    }

    pub fn import(self) {
        spawn_local(async move {
            match ipc::call::<usize>("import_files", json!({})).await {
                Ok(0) => {}
                Ok(n) => self.say(format!("Imported {n}")),
                Err(e) => self.error(e),
            }
        });
    }

    pub fn export(self, ids: Vec<String>) {
        spawn_local(async move {
            match ipc::call::<bool>("export_styles", json!({ "ids": ids })).await {
                Ok(true) => self.say("Exported"),
                Ok(false) => {}
                Err(e) => self.error(e),
            }
        });
    }

    pub fn definition(self, id: &str) -> Option<Definition> {
        self.library.with(|l| l.iter().find(|d| d.id() == id).cloned())
    }

    pub fn name_of(self, id: &str) -> String {
        self.definition(id).map(|d| d.style.display_name).unwrap_or_default()
    }
}
