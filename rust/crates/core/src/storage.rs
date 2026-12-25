//! The data folder (`%APPDATA%\CrosshairOverlay` on Windows): settings, the crosshair library, import and export.

pub use crate::parse_hex;
use crate::api::BackupPreview;
use crate::creator::Drawing;
use crate::settings::Settings;
use crate::style::{Definition, Shape, Style};
use serde_json::{json, Value};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};

const MAX_IMPORT_BYTES: u64 = 8 * 1024 * 1024;
const MAX_PACK_ITEMS: usize = 1000;
const XHAIR: &str = "crosshair-overlay-xhair-v1";
const XPACK: &str = "crosshair-overlay-xpack-v1";

pub fn app_dir() -> PathBuf {
    data_base().unwrap_or_else(std::env::temp_dir).join("CrosshairOverlay")
}

#[cfg(windows)]
fn data_base() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

#[cfg(target_os = "macos")]
fn data_base() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Application Support"))
}

/// The XDG data folder. Inside Flatpak this already points into the app's own sandbox folder.
#[cfg(not(any(windows, target_os = "macos")))]
fn data_base() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
}

pub fn slug(value: &str) -> String {
    let mut out = String::new();
    for c in value.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches(['-', '_']);
    let out: String = out.chars().take(80).collect();
    if out.is_empty() { "crosshair".into() } else { out }
}

fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

fn read_json(path: &Path) -> io::Result<Value> {
    if fs::metadata(path)?.len() > MAX_IMPORT_BYTES {
        return Err(bad("file is larger than 8 MB"));
    }
    let text = fs::read_to_string(path)?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| bad(e.to_string()))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Loads settings. A damaged file is kept aside and the backup is used; the message says so.
pub fn load_settings(dir: &Path) -> (Settings, Option<String>) {
    let main = dir.join("settings.json");
    let backup = dir.join("settings.json.bak");
    let parse = |p: &Path| -> io::Result<Settings> {
        serde_json::from_value(read_json(p)?).map_err(|e| bad(e.to_string()))
    };
    let (mut settings, warning) = match parse(&main) {
        Ok(s) => (s, None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (Settings::default(), None),
        Err(_) => {
            let _ = fs::copy(&main, dir.join("settings.corrupt.json"));
            match parse(&backup) {
                Ok(s) => (s, Some("Settings were recovered from the backup.".to_string())),
                Err(_) => (
                    Settings::default(),
                    Some("Settings could not be read. The damaged file was kept.".to_string()),
                ),
            }
        }
    };
    if settings.crosshair_storage_path.is_empty() {
        settings.crosshair_storage_path = dir.join("crosshairs").to_string_lossy().into_owned();
    }
    (settings, warning)
}

pub fn save_settings(dir: &Path, settings: &Settings) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let main = dir.join("settings.json");
    let bytes = serde_json::to_vec_pretty(settings)?;
    // Saving what is already there must not replace the backup with a copy of the current file.
    if fs::read(&main).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    if read_json(&main).is_ok() {
        fs::copy(&main, dir.join("settings.json.bak"))?;
    }
    write_atomic(&main, &bytes)
}

fn fingerprint(bytes: &[u8]) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn parse_backup(dir: &Path) -> io::Result<(Settings, String, u64)> {
    let path = dir.join("settings.json.bak");
    if fs::metadata(&path)?.len() > MAX_IMPORT_BYTES {
        return Err(bad("file is larger than 8 MB"));
    }
    let bytes = fs::read(&path)?;
    let text = std::str::from_utf8(&bytes).map_err(|e| bad(e.to_string()))?;
    let mut settings: Settings =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| bad(e.to_string()))?;
    if settings.crosshair_storage_path.is_empty() {
        settings.crosshair_storage_path = dir.join("crosshairs").to_string_lossy().into_owned();
    }
    let modified = fs::metadata(&path)?.modified().ok();
    let modified = modified.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
    Ok((settings, fingerprint(&bytes), modified))
}

/// The groups 1.x names in its preview.
const BACKUP_GROUPS: [(&str, &[&str]); 8] = [
    ("Appearance, size and position", &["theme_mode", "accent_color", "selected_size_percent", "global_size_percent", "offset_x", "offset_y", "monitor_offsets"]),
    ("Crosshair and overlay", &["selected_style_id", "overlay_enabled", "auto_enable_on_fullscreen", "crosshair_storage_path"]),
    ("Zoom", &["beta_zoom"]),
    ("Game profiles and loadouts", &["game_profiles", "auto_switch_game_profiles"]),
    ("Aiming, firing and hotkeys", &["reactive", "quick_switch_next_hotkey", "quick_switch_previous_hotkey", "quick_switch_favorite_hotkey"]),
    ("Favorites, collections and tags", &["favorite_style_ids", "recent_style_ids", "library_collections", "library_tags"]),
    ("Accessibility", &["accessibility"]),
    ("Startup and updates", &["auto_update_on_startup", "run_on_startup_tray"]),
];

pub fn preview_backup(dir: &Path, current: &Settings) -> BackupPreview {
    let (backup, fingerprint, modified_ms) = match parse_backup(dir) {
        Ok(found) => found,
        Err(e) => {
            let unavailable = if e.kind() == io::ErrorKind::NotFound {
                "There is no settings backup yet."
            } else {
                "The settings backup cannot be read. It was left as it is."
            };
            return BackupPreview { unavailable: unavailable.into(), ..BackupPreview::default() };
        }
    };
    let (before, after) = (json!(current), json!(backup));
    let changed = BACKUP_GROUPS
        .iter()
        .filter(|(_, keys)| keys.iter().any(|key| before.get(key) != after.get(key)))
        .map(|(label, _)| label.to_string())
        .collect();
    let count = |key: &str| backup.other.get(key).and_then(Value::as_array).map_or(0, Vec::len);
    BackupPreview {
        unavailable: String::new(),
        fingerprint,
        modified_ms,
        changed,
        games: count("game_profiles"),
        collections: count("library_collections"),
        favorites: backup.favorite_style_ids.len(),
        zoom_quality: backup.zoom().runtime_mode,
        overlay_enabled: backup.overlay_enabled,
    }
}

/// The backup, but only if it is still the file that was previewed.
pub fn read_backup(dir: &Path, expected: &str) -> io::Result<Settings> {
    let (settings, found, _) = parse_backup(dir)?;
    if found != expected {
        return Err(bad("The backup changed after you looked at it. Review it again."));
    }
    Ok(settings)
}

fn parse_definition(value: &Value) -> io::Result<Definition> {
    if value.get("format").and_then(Value::as_str) != Some(XHAIR) {
        return Err(bad("not an .xhair crosshair"));
    }
    let mut def: Definition =
        serde_json::from_value(value.clone()).map_err(|e| bad(e.to_string()))?;
    if def.style.style_id.is_empty() {
        def.style.style_id = slug(&def.style.display_name);
    }
    def.style = def.style.clamped();
    Ok(def)
}

fn parse_creator(value: &Value) -> io::Result<Definition> {
    let format = value.get("format").and_then(Value::as_str).unwrap_or_default();
    if !format.starts_with("crosshair-overlay-creator-") {
        return Err(bad("not a .chgrid crosshair"));
    }
    let name = value.get("name").and_then(Value::as_str).unwrap_or("Custom Crosshair");
    let grid = value.get("grid_size").and_then(Value::as_i64).unwrap_or(32).clamp(8, 64) as i32;
    let cells_of = |v: &Value| -> Vec<[i32; 2]> {
        v.get("filled_cells")
            .and_then(|c| serde_json::from_value(c.clone()).ok())
            .unwrap_or_default()
    };
    let mut cells = match value.get("layers").and_then(Value::as_array) {
        Some(layers) if !layers.is_empty() => layers
            .iter()
            .take(32)
            .filter(|l| l.get("visible").and_then(Value::as_bool).unwrap_or(true))
            .flat_map(cells_of)
            .collect(),
        _ => cells_of(value),
    };
    cells.sort_unstable_by_key(|c| (c[1], c[0]));
    cells.dedup();
    let color = value.get("color_hex").and_then(Value::as_str).and_then(parse_hex);
    let [r, g, b] = color.unwrap_or([255; 3]);
    let id = value.get("style_id").and_then(Value::as_str).filter(|s| !s.is_empty());
    let style = Style {
        style_id: id.map(str::to_string).unwrap_or_else(|| slug(name)),
        display_name: name.to_string(),
        shape: Shape::CustomGrid,
        color_rgba: [r, g, b, 255],
        center_dot: false,
        center_dot_size: 1,
        custom_grid_size: grid,
        custom_filled_cells: cells,
        custom_cell_size: ((32.0 / grid.max(16) as f32).round() as i32).clamp(1, 4),
        ..Style::default()
    }
    .clamped();
    Ok(Definition {
        style,
        family: "Creator Grid".into(),
        description: "Imported from grid creator file.".into(),
        tags: vec!["creator".into(), "grid".into(), "custom".into()],
        ..Definition::default()
    })
}

/// Reads any supported file into crosshair definitions.
pub fn read_file(path: &Path) -> io::Result<Vec<Definition>> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    let value = read_json(path)?;
    match ext.as_str() {
        "xhair" => Ok(vec![parse_definition(&value)?]),
        "chgrid" => Ok(vec![parse_creator(&value)?]),
        "xpack" => {
            if value.get("format").and_then(Value::as_str) != Some(XPACK) {
                return Err(bad("not an .xpack pack"));
            }
            let items = value.get("crosshairs").and_then(Value::as_array);
            let items = items.ok_or_else(|| bad("pack has no crosshairs"))?;
            if items.len() > MAX_PACK_ITEMS {
                return Err(bad("pack has more than 1000 crosshairs"));
            }
            items.iter().map(parse_definition).collect()
        }
        "chpack" => {
            if value.get("format").and_then(Value::as_str) != Some("crosshair-overlay-pack-v1") {
                return Err(bad("not a .chpack file"));
            }
            let style: Style =
                serde_json::from_value(value["style"].clone()).map_err(|e| bad(e.to_string()))?;
            Ok(vec![Definition {
                style: style.clamped(),
                family: "Legacy Pack".into(),
                description: "Imported from legacy .chpack format.".into(),
                ..Definition::default()
            }])
        }
        _ => Err(bad("unsupported file type")),
    }
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() && depth > 0 {
            walk(&entry.path(), depth - 1, out);
        } else if kind.is_file() {
            out.push(entry.path());
        }
    }
}

fn push_unique(list: &mut Vec<Definition>, mut def: Definition) {
    let base = def.style.style_id.clone();
    let mut n = 2;
    while list.iter().any(|d| d.style.style_id == def.style.style_id) {
        def.style.style_id = format!("{base}_{n}");
        n += 1;
    }
    list.push(def);
}

/// Built-ins plus everything in the user's folder. Returns unreadable files instead of hiding them.
pub fn load_library(root: &Path) -> (Vec<Definition>, Vec<String>) {
    let mut list = crate::builtin_catalog();
    for def in &mut list {
        def.source_type = "builtin".into();
    }
    let mut problems = Vec::new();
    let groups: [(&str, u32, &str); 5] = [
        ("custom", 6, "custom"),
        ("creator", 6, "creator"),
        ("imports", 6, "import"),
        ("legacy", 6, "legacy_pack"),
        ("", 0, "plugin_pack"),
    ];
    for (folder, depth, source) in groups {
        let mut files = Vec::new();
        walk(&root.join(folder), depth, &mut files);
        files.sort();
        for file in files {
            let ext = file.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
            if !matches!(ext.as_str(), "xhair" | "xpack" | "chgrid" | "chpack") {
                continue;
            }
            // Import bundles keep the original file and replaced copies next to `items`.
            if folder == "imports" && !file.components().any(|c| c.as_os_str() == "items") {
                continue;
            }
            match read_file(&file) {
                Ok(defs) => {
                    for mut def in defs {
                        def.source_type = source.into();
                        def.source_path = Some(file.to_string_lossy().into_owned());
                        push_unique(&mut list, def);
                    }
                }
                Err(e) => problems.push(format!(
                    "{}: {e}",
                    file.file_name().unwrap_or_default().to_string_lossy()
                )),
            }
        }
    }
    (list, problems)
}

fn to_xhair(def: &Definition) -> Value {
    let mut value = serde_json::to_value(def).unwrap_or_else(|_| json!({}));
    value["format"] = XHAIR.into();
    value["source_path"] = Value::Null;
    value
}

/// Copies a file into its own import bundle. Returns how many crosshairs it held.
pub fn import_file(root: &Path, source: &Path) -> io::Result<usize> {
    let defs = read_file(source)?;
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let items = root.join("imports").join(format!("{}_{stamp}", slug(&stem))).join("items");
    fs::create_dir_all(&items)?;
    // A drawing is copied as it is, so its layers stay editable.
    if source.extension().is_some_and(|e| e.eq_ignore_ascii_case("chgrid")) {
        fs::copy(source, items.join(format!("{}.chgrid", slug(&stem))))?;
        return Ok(1);
    }
    for (i, def) in defs.iter().enumerate() {
        let name = format!("{i:03}-{}.xhair", slug(def.id()));
        fs::write(items.join(name), serde_json::to_vec_pretty(&to_xhair(def))?)?;
    }
    Ok(defs.len())
}

/// `.xhair` for one crosshair, `.xpack` for several.
pub fn export_file(target: &Path, defs: &[&Definition]) -> io::Result<()> {
    let value = match defs {
        [] => return Err(bad("nothing selected")),
        [one] if target.extension().is_some_and(|e| e.eq_ignore_ascii_case("xhair")) => {
            to_xhair(one)
        }
        many => json!({
            "format": XPACK,
            "crosshairs": many.iter().map(|d| to_xhair(d)).collect::<Vec<_>>(),
        }),
    };
    write_atomic(target, &serde_json::to_vec_pretty(&value)?)
}

/// Saves a user variant into `custom/` and returns its ID.
pub fn save_custom(root: &Path, mut def: Definition) -> io::Result<String> {
    let dir = root.join("custom");
    fs::create_dir_all(&dir)?;
    let base = slug(&def.style.display_name);
    let mut id = format!("custom-{base}");
    let mut n = 2;
    while dir.join(format!("{id}.xhair")).exists() {
        id = format!("custom-{base}-{n}");
        n += 1;
    }
    def.style.style_id = id.clone();
    def.style = def.style.clamped();
    def.source_type = "custom".into();
    write_atomic(&dir.join(format!("{id}.xhair")), &serde_json::to_vec_pretty(&to_xhair(&def))?)?;
    Ok(id)
}

/// The drawing behind a `.chgrid` file.
pub fn read_drawing(path: &Path) -> io::Result<Drawing> {
    parse_creator(&read_json(path)?)?;
    Ok(Drawing::from_value(&read_json(path)?))
}

/// Writes a drawing and returns its ID. `existing` is the file it was opened from; only a
/// `.chgrid` inside `creator/` is overwritten, anything else becomes a new drawing.
pub fn save_drawing(root: &Path, mut drawing: Drawing, existing: Option<&Path>, taken: &[&str]) -> io::Result<String> {
    let dir = root.join("creator");
    fs::create_dir_all(&dir)?;
    drawing.normalize();
    let own = existing.filter(|p| {
        p.starts_with(&dir) && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("chgrid")) && p.is_file()
    });
    let path = match own {
        Some(path) => path.to_path_buf(),
        None => {
            let base = slug(&drawing.name);
            let mut id = base.clone();
            let mut n = 2;
            while taken.contains(&id.as_str()) || dir.join(format!("{id}.chgrid")).exists() {
                id = format!("{base}-{n}");
                n += 1;
            }
            drawing.style_id = id.clone();
            dir.join(format!("{id}.chgrid"))
        }
    };
    write_atomic(&path, &serde_json::to_vec_pretty(&drawing)?)?;
    Ok(drawing.style_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cc-core-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn export_then_import_keeps_the_shape() {
        let dir = temp("io");
        let all = crate::builtin_catalog();
        let pack = dir.join("two.xpack");
        export_file(&pack, &[&all[0], &all[1]]).unwrap();
        assert_eq!(import_file(&dir.join("lib"), &pack).unwrap(), 2);
        let (list, problems) = load_library(&dir.join("lib"));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(list.len(), all.len() + 2);
        assert_eq!(list[all.len()].id(), format!("{}_2", all[0].id()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hostile_sizes_are_clamped_and_broken_files_reported() {
        let dir = temp("clamp");
        fs::create_dir_all(dir.join("custom")).unwrap();
        fs::write(
            dir.join("custom/big.xhair"),
            format!(r#"{{"format":"{XHAIR}","style":{{"style_id":"big","arm_length":2000000000}}}}"#),
        )
        .unwrap();
        fs::write(dir.join("custom/broken.xhair"), "[").unwrap();
        let (list, problems) = load_library(&dir);
        assert_eq!(list.iter().find(|d| d.id() == "big").unwrap().style.arm_length, 200);
        assert_eq!(problems.len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_saved_drawing_reopens_with_its_layers() {
        let dir = temp("drawing");
        let mut drawing = Drawing::blank();
        drawing.layers[0].filled_cells = vec![[1, 1]];
        let mut dot = drawing.layers[0].clone();
        dot.id = "dot".into();
        dot.visible = false;
        drawing.layers.push(dot);
        let id = save_drawing(&dir, drawing.clone(), None, &["my-crosshair"]).unwrap();
        assert_eq!(id, "my-crosshair-2");
        let (list, problems) = load_library(&dir);
        let def = list.iter().find(|d| d.id() == id).unwrap();
        assert!(problems.is_empty() && def.source_type == "creator", "{problems:?}");
        let path = PathBuf::from(def.source_path.clone().unwrap());
        let mut again = read_drawing(&path).unwrap();
        assert_eq!(again.layers.len(), 2);
        again.name = "Renamed".into();
        assert_eq!(save_drawing(&dir, again, Some(&path), &[]).unwrap(), id);
        assert_eq!(read_drawing(&path).unwrap().name, "Renamed");
        // An import keeps the layers too.
        assert_eq!(import_file(&dir.join("other"), &path).unwrap(), 1);
        let (list, _) = load_library(&dir.join("other"));
        let imported = PathBuf::from(list.last().unwrap().source_path.clone().unwrap());
        assert_eq!(read_drawing(&imported).unwrap().layers.len(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_the_previewed_backup_is_restored() {
        let dir = temp("backup");
        let mut s = load_settings(&dir).0;
        assert!(!preview_backup(&dir, &s).unavailable.is_empty());
        save_settings(&dir, &s).unwrap();
        s.accent_color = "#112233".into();
        s.favorite_style_ids = vec!["a".into()];
        save_settings(&dir, &s).unwrap();
        // Saving the same thing again keeps the older state as the backup.
        save_settings(&dir, &s).unwrap();
        let preview = preview_backup(&dir, &s);
        assert_eq!(preview.changed, ["Appearance, size and position", "Favorites, collections and tags"]);
        assert_eq!(preview.favorites, 0);
        assert!(read_backup(&dir, "0").is_err());
        assert_eq!(read_backup(&dir, &preview.fingerprint).unwrap().accent_color, "#A923E2");
        s.overlay_enabled = false;
        save_settings(&dir, &s).unwrap();
        assert!(read_backup(&dir, &preview.fingerprint).is_err(), "changed since the preview");
        fs::write(dir.join("settings.json.bak"), "[").unwrap();
        assert!(!preview_backup(&dir, &s).unavailable.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn damaged_settings_fall_back_to_the_backup() {
        let dir = temp("settings");
        let mut s = Settings { accent_color: "#112233".into(), ..Settings::default() };
        save_settings(&dir, &s).unwrap();
        s.accent_color = "#445566".into();
        save_settings(&dir, &s).unwrap();
        fs::write(dir.join("settings.json"), "{").unwrap();
        let (loaded, warning) = load_settings(&dir);
        assert_eq!(loaded.accent_color, "#112233");
        assert!(warning.is_some());
        fs::remove_dir_all(dir).unwrap();
    }
}
