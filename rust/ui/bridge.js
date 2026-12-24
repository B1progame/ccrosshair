// The only JavaScript: a thin door to Tauri, with an in-memory stand-in so the
// interface can be opened in a normal browser while developing it.
(() => {
  const tauri = window.__TAURI__;
  let demo;
  const snapshot = () => ({ ...demo, profiles: demo.profiles });

  async function fake(command, args) {
    demo ??= {
      settings: { selected_style_id: "classic_cross", overlay_enabled: true, theme_mode: "dark",
        accent_color: "#67D4AE", global_size_percent: 100, selected_size_percent: 100 },
      profiles: [], active_style_id: "classic_cross", active_game: "", warnings: [],
    };
    const s = demo.settings;
    if (command === "get_library") return (await fetch("/catalog.json")).json();
    if (command === "set_overlay") s.overlay_enabled = args.on;
    if (command === "select_style") s.selected_style_id = demo.active_style_id = args.id;
    if (command === "toggle_favorite") {
      const list = (s.favorite_style_ids ??= []);
      s.favorite_style_ids = list.includes(args.id) ? list.filter((x) => x !== args.id) : [...list, args.id];
    }
    if (command === "set_prefs") {
      const p = args.prefs;
      if (p.theme) s.theme_mode = p.theme;
      if (p.accent) s.accent_color = p.accent;
      if (p.size) s.global_size_percent = p.size;
      s.reactive ??= {};
      for (const k of ["ads_enabled", "ads_mode", "ads_action", "ads_style_id"]) if (p[k] != null) s.reactive[k] = p[k];
    }
    if (command === "scan_games") return [];
    if (["import_files"].includes(command)) return 0;
    return snapshot();
  }

  // Tells the glass pane under the pointer where to draw its highlight.
  let pending = false;
  addEventListener("pointermove", (e) => {
    if (pending) return;
    pending = true;
    requestAnimationFrame(() => {
      pending = false;
      const pane = e.target.closest?.(".rail, .now, .filters, .inspector, .board-wrap, .line, .row-card");
      if (!pane) return;
      const box = pane.getBoundingClientRect();
      pane.style.setProperty("--mx", `${e.clientX - box.left}px`);
      pane.style.setProperty("--my", `${e.clientY - box.top}px`);
    });
  }, { passive: true });

  window.cc = {
    call: async (command, json) => {
      const args = JSON.parse(json);
      const out = await (tauri ? tauri.core.invoke(command, args) : fake(command, args));
      return JSON.stringify(out ?? null);
    },
    on: (event, callback) => tauri?.event.listen(event, (e) => callback(JSON.stringify(e.payload ?? null))),
    // Morphs matching elements between two states where the webview supports it.
    transition: (change) =>
      document.startViewTransition && !document.documentElement.classList.contains("still")
        ? document.startViewTransition(change)
        : change(),
  };
})();
