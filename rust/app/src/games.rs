//! Finds installed Steam and Epic games. Reads launcher manifests only; never touches a game.

use cc_core::api::Profile;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// The value of `"key" "value"` lines in Valve's KeyValues files.
fn vdf_values(text: &str, key: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split('"').collect();
            (parts.len() >= 4 && parts[1].eq_ignore_ascii_case(key))
                .then(|| parts[3].replace("\\\\", "\\"))
        })
        .collect()
}

/// Steam sometimes stores "appid_123" as the name; the install folder still says what it is.
fn real_title(title: String, folder: &str) -> String {
    if title.starts_with("appid_") {
        folder.replace('_', " ")
    } else {
        title
    }
}

fn exes(dir: &Path, depth: u32, out: &mut Vec<(u64, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if kind.is_dir() && depth > 0 {
            if !["redist", "_commonredist", "directx", "easyanticheat", "battleye"].contains(&name.as_str()) {
                exes(&entry.path(), depth - 1, out);
            }
        } else if name.ends_with(".exe")
            && !["unins", "crash", "setup", "redist", "report", "helper"].iter().any(|w| name.contains(w))
        {
            out.push((entry.metadata().map(|m| m.len()).unwrap_or(0), entry.path()));
        }
    }
}

/// Every plausible game executable, largest first, so whichever one runs is recognised.
fn profile(game_id: String, title: String, source: &str, dir: &Path) -> Option<Profile> {
    let mut found = Vec::new();
    exes(dir, 4, &mut found);
    found.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
    found.truncate(4);
    let first = found.first()?.1.to_string_lossy().into_owned();
    let names = found
        .iter()
        .filter_map(|(_, p)| Some(p.file_name()?.to_string_lossy().to_lowercase()))
        .collect();
    Some(Profile {
        game_id,
        title,
        source: source.into(),
        executable_names: names,
        executable_path: first,
        ..Profile::default()
    })
}

fn steam(out: &mut Vec<Profile>) {
    let roots = ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(|v| std::env::var_os(v))
        .map(|p| PathBuf::from(p).join("Steam"));
    let mut libraries: Vec<PathBuf> = Vec::new();
    for root in roots {
        if let Ok(text) = fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
            libraries.push(root);
            libraries.extend(vdf_values(&text, "path").into_iter().map(PathBuf::from));
        }
    }
    libraries.sort();
    libraries.dedup();
    for library in libraries {
        let apps = library.join("steamapps");
        let Ok(entries) = fs::read_dir(&apps) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = fs::read_to_string(entry.path()) else { continue };
            let first = |key| vdf_values(&text, key).into_iter().next();
            let (Some(id), Some(title), Some(folder)) = (first("appid"), first("name"), first("installdir")) else {
                continue;
            };
            if id == "228980" || title.starts_with("Proton ") {
                continue;
            }
            let dir = apps.join("common").join(&folder);
            out.extend(profile(format!("steam:{id}"), real_title(title, &folder), "steam", &dir));
        }
    }
}

fn epic(out: &mut Vec<Profile>) {
    let Some(data) = std::env::var_os("PROGRAMDATA") else { return };
    let dir = PathBuf::from(data).join("Epic/EpicGamesLauncher/Data/Manifests");
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let Ok(text) = fs::read_to_string(entry.path()) else { continue };
        let Ok(json) = serde_json::from_str::<Value>(&text) else { continue };
        let (Some(app), Some(title), Some(location)) = (
            json["AppName"].as_str(),
            json["DisplayName"].as_str(),
            json["InstallLocation"].as_str(),
        ) else {
            continue;
        };
        out.extend(profile(format!("epic:{app}"), title.into(), "epic", Path::new(location)));
    }
}

pub fn scan() -> Vec<Profile> {
    let mut out = Vec::new();
    steam(&mut out);
    epic(&mut out);
    out.sort_by_key(|p| p.title.to_lowercase());
    out.dedup_by(|a, b| a.game_id == b.game_id);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_placeholder_names_with_the_folder() {
        assert_eq!(real_title("appid_255710".into(), "Cities_Skylines"), "Cities Skylines");
        assert_eq!(real_title("Bloons TD 6".into(), "BloonsTD6"), "Bloons TD 6");
    }

    #[test]
    fn reads_escaped_vdf_paths() {
        assert_eq!(vdf_values("\t\"path\"\t\t\"D:\\\\Games\"", "path"), ["D:\\Games"]);
    }
}
