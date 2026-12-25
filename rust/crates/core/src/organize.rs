//! Collections, the user's own tags and the duplicate finder.
//! Collections and tags live in `settings.json` as `library_collections` and `library_tags`, as in 1.x.

use crate::settings::Settings;
use crate::style::Definition;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub const MAX_COLLECTIONS: usize = 50;
pub const MAX_IN_COLLECTION: usize = 500;
pub const MAX_TAGS: usize = 32;
pub const MAX_TAG_LENGTH: usize = 32;

#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub style_ids: Vec<String>,
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(|v| v.as_str()).map(str::to_string).collect()
}

fn entry(value: &Value) -> Option<Collection> {
    let id = value["collection_id"].as_str().filter(|id| !id.is_empty())?;
    let name = value["name"].as_str().filter(|n| !n.trim().is_empty())?;
    Some(Collection { id: id.into(), name: name.trim().into(), style_ids: strings(&value["style_ids"]) })
}

pub fn collections(settings: &Settings) -> Vec<Collection> {
    let raw = settings.other.get("library_collections").and_then(Value::as_array);
    raw.into_iter().flatten().filter_map(entry).collect()
}

/// The stored array itself, so entries and keys this version does not know are never dropped.
fn raw_collections(settings: &mut Settings) -> &mut Vec<Value> {
    let slot = settings.other.entry("library_collections").or_insert_with(|| json!([]));
    if !slot.is_array() {
        *slot = json!([]);
    }
    slot.as_array_mut().expect("just made an array")
}

/// Adds `ids` to the list, keeping each once.
fn merge(list: &mut Vec<String>, ids: &[String]) -> Result<(), String> {
    for id in ids {
        if !list.contains(id) {
            list.push(id.clone());
        }
    }
    if list.len() > MAX_IN_COLLECTION {
        return Err(format!("A collection holds at most {MAX_IN_COLLECTION} crosshairs."));
    }
    Ok(())
}

/// Creates a collection and returns its ID. `stamp` makes the ID unique.
pub fn create_collection(settings: &mut Settings, name: &str, ids: &[String], stamp: u64) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 64 {
        return Err("A collection name has 1 to 64 characters.".into());
    }
    let existing = collections(settings);
    if existing.iter().any(|c| c.name.to_lowercase() == name.to_lowercase()) {
        return Err("A collection with that name already exists.".into());
    }
    if existing.len() >= MAX_COLLECTIONS {
        return Err(format!("There can be at most {MAX_COLLECTIONS} collections."));
    }
    let mut style_ids = Vec::new();
    merge(&mut style_ids, ids)?;
    let mut n = 0;
    let id = loop {
        let id = format!("collection-{}", stamp + n);
        if !existing.iter().any(|c| c.id == id) {
            break id;
        }
        n += 1;
    };
    raw_collections(settings).push(json!({ "collection_id": id, "name": name, "style_ids": style_ids }));
    Ok(id)
}

/// Renames a collection; its ID, members and unknown keys stay.
pub fn rename_collection(settings: &mut Settings, id: &str, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 64 {
        return Err("A collection name has 1 to 64 characters.".into());
    }
    if collections(settings).iter().any(|c| c.id != id && c.name.to_lowercase() == name.to_lowercase()) {
        return Err("A collection with that name already exists.".into());
    }
    let found = raw_collections(settings).iter_mut().find(|c| c["collection_id"] == id);
    found.ok_or("That collection no longer exists.")?["name"] = name.into();
    Ok(())
}

pub fn delete_collection(settings: &mut Settings, id: &str) {
    raw_collections(settings).retain(|c| c["collection_id"] != id);
}

pub fn set_members(settings: &mut Settings, id: &str, ids: &[String], add: bool) -> Result<(), String> {
    let found = raw_collections(settings).iter_mut().find(|c| c["collection_id"] == id);
    let found = found.ok_or("That collection no longer exists.")?;
    let mut list = strings(&found["style_ids"]);
    if add {
        merge(&mut list, ids)?;
    } else {
        list.retain(|x| !ids.contains(x));
    }
    found["style_ids"] = list.into();
    Ok(())
}

pub fn tags(settings: &Settings) -> BTreeMap<String, Vec<String>> {
    let raw = settings.other.get("library_tags").and_then(Value::as_object);
    raw.into_iter().flatten().map(|(id, list)| (id.clone(), strings(list))).collect()
}

/// Lower case, trimmed, each once, within the 1.x limits.
pub fn clean_tags(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in list {
        let tag = tag.trim().to_lowercase();
        if !tag.is_empty() && tag.chars().count() <= MAX_TAG_LENGTH && !out.contains(&tag) && out.len() < MAX_TAGS {
            out.push(tag);
        }
    }
    out
}

pub fn set_tags(settings: &mut Settings, style_id: &str, list: &[String]) {
    let slot = settings.other.entry("library_tags").or_insert_with(|| json!({}));
    if !slot.is_object() {
        *slot = Value::Object(Map::new());
    }
    let Some(map) = slot.as_object_mut() else { return };
    let list = clean_tags(list);
    if list.is_empty() {
        map.remove(style_id);
    } else {
        map.insert(style_id.into(), list.into());
    }
}

/// Groups of crosshairs with the same geometry. Colour and outline are ignored, as in 1.x.
pub fn duplicates(library: &[Definition]) -> Vec<Vec<String>> {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut order = Vec::new();
    for def in library {
        let s = &def.style;
        let mut cells = s.custom_filled_cells.clone();
        cells.sort_unstable();
        cells.dedup();
        let signature = format!(
            "{:?}",
            (
                (s.shape, s.arm_length, s.gap, s.thickness, s.center_dot, s.center_dot_size),
                (s.circle_radius, s.circle_thickness, s.t_style, s.rotation_degrees, s.animation),
                (s.custom_grid_size, s.custom_cell_size, cells),
            )
        );
        let group = groups.entry(signature.clone()).or_default();
        if group.is_empty() {
            order.push(signature);
        }
        group.push(def.id().to_string());
    }
    order.into_iter().filter_map(|key| groups.remove(&key)).filter(|g| g.len() > 1).take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Style;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn collections_keep_what_they_do_not_understand() {
        let mut s: Settings = serde_json::from_value(json!({
            "library_collections": [{"collection_id":"a","name":"Old","style_ids":["x"],"colour":"red"}, {"odd":1}]
        }))
        .unwrap();
        let id = create_collection(&mut s, " New ", &ids(&["y", "y"]), 7).unwrap();
        set_members(&mut s, "a", &ids(&["z", "x"]), true).unwrap();
        assert!(create_collection(&mut s, "new", &[], 8).is_err(), "same name");
        let all = collections(&s);
        assert_eq!(all[0].style_ids, ids(&["x", "z"]));
        assert_eq!((all[1].name.as_str(), all[1].style_ids.len()), ("New", 1));
        assert_eq!(s.other["library_collections"][0]["colour"], "red");
        assert_eq!(s.other["library_collections"][1]["odd"], 1);
        delete_collection(&mut s, &id);
        assert_eq!(collections(&s).len(), 1);
    }

    #[test]
    fn renaming_keeps_members_and_refuses_taken_names() {
        let mut s: Settings = serde_json::from_value(json!({
            "library_collections": [
                {"collection_id":"a","name":"Old","style_ids":["x"],"colour":"red"},
                {"collection_id":"b","name":"Other","style_ids":[]}
            ]
        }))
        .unwrap();
        rename_collection(&mut s, "a", " Rifles ").unwrap();
        assert_eq!(collections(&s)[0].name, "Rifles");
        assert_eq!(collections(&s)[0].style_ids, ids(&["x"]));
        assert_eq!(s.other["library_collections"][0]["colour"], "red");
        rename_collection(&mut s, "a", "rifles").unwrap();
        assert!(rename_collection(&mut s, "a", "OTHER").is_err(), "taken");
        assert!(rename_collection(&mut s, "a", "  ").is_err(), "empty");
        assert!(rename_collection(&mut s, "gone", "New").is_err(), "missing");
    }

    #[test]
    fn tags_are_cleaned_and_empty_entries_disappear() {
        let mut s = Settings::default();
        set_tags(&mut s, "a", &ids(&[" Small ", "small", "", &"x".repeat(33)]));
        assert_eq!(tags(&s)["a"], ids(&["small"]));
        set_tags(&mut s, "a", &[]);
        assert!(tags(&s).is_empty());
    }

    #[test]
    fn colour_does_not_make_a_different_shape() {
        let def = |id: &str, gap: i32, red: u8| Definition {
            style: Style { style_id: id.into(), gap, color_rgba: [red, 0, 0, 255], ..Style::default() },
            ..Definition::default()
        };
        let list = [def("a", 4, 1), def("b", 5, 1), def("c", 4, 200)];
        assert_eq!(duplicates(&list), vec![ids(&["a", "c"])]);
    }
}
