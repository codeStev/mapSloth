//! The scene documents a send writes: marked as MapSloth's, and merged with
//! what the scene in Foundry holds already (ADR-0073, ADR-0084).

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value, json};

/// The flag scope marking what MapSloth wrote into a scene.
pub(super) const SCOPE: &str = "mapsloth";

/// Embedded collections MapSloth writes, with their Foundry document
/// names (for UUIDs).
const COLLECTIONS: [(&str, &str); 5] = [
    ("levels", "Level"),
    ("walls", "Wall"),
    ("lights", "AmbientLight"),
    ("regions", "Region"),
    ("tiles", "Tile"),
];

/// The scene data marked as MapSloth's (ADR-0073): every embedded
/// document carries `flags.mapsloth.hash`, a hash of its data; walls and
/// lights without an id get one from that hash, so unchanged ones keep it.
pub(super) fn marked(mut document: Value) -> Value {
    for (collection, _) in COLLECTIONS {
        let Some(docs) = document[collection].as_array_mut() else {
            continue;
        };
        let mut used = HashSet::new();
        for doc in docs.iter_mut() {
            let Some(object) = doc.as_object_mut() else {
                continue;
            };
            let hash = content_hash(object);
            if !object.contains_key("_id") {
                // Identical documents (doubled walls) get distinct ids.
                let mut id = hash.clone();
                let mut n = 0u32;
                while !used.insert(id.clone()) {
                    n += 1;
                    id = format!("{:016x}", fnv(format!("{hash}#{n}").as_bytes()));
                }
                object.insert("_id".into(), Value::String(id));
            }
            let flags = object.entry("flags").or_insert_with(|| json!({}));
            flags[SCOPE] = json!({ "hash": hash });
        }
    }
    document["flags"][SCOPE] = json!({ "export": 1 });
    document
}

/// `document` with what scene `old` has beyond it: its own settings
/// (permissions, navigation, …) and other modules' flags. Embedded
/// collections are left out: the relay merges those by id.
pub(super) fn keep_theirs(old: &Value, mut document: Value) -> Value {
    let (Some(old), Some(new)) = (old.as_object(), document.as_object_mut()) else {
        return document;
    };
    for (key, value) in old {
        let ours = matches!(key.as_str(), "_stats" | "folder" | "flags");
        if !ours && !value.is_array() && !new.contains_key(key) {
            new.insert(key.clone(), value.clone());
        }
    }
    if let Some(flags) = old.get("flags").and_then(Value::as_object) {
        let mine = new.entry("flags").or_insert_with(|| json!({}));
        for (scope, value) in flags {
            if scope != SCOPE {
                mine[scope] = value.clone();
            }
        }
    }
    document
}

/// `document` without the tiles scene `old` has unchanged (same id, the
/// content hash): the relay would merge ours over them, undoing what the
/// GM did with them in play (revealed, moved, ADR-0084).
pub(super) fn without_unchanged_tiles(old: &Value, mut document: Value) -> Value {
    let kept: HashSet<&str> = old["tiles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| !t["flags"][SCOPE]["hash"].is_null())
        .filter_map(|t| t["_id"].as_str())
        .collect();
    if let Some(tiles) = document["tiles"].as_array_mut() {
        tiles.retain(|t| t["_id"].as_str().is_none_or(|id| !kept.contains(id)));
    }
    document
}

/// Whether MapSloth sent `scene` (its own flag, ADR-0073).
pub(super) fn sent_by_mapsloth(scene: &Value) -> bool {
    !scene["flags"][SCOPE].is_null()
}

/// `document` with scene id `own` replaced by `target`: its `_id` and the
/// teleport destinations naming it (`Scene.<id>.Region.…`).
pub(super) fn retarget(mut document: Value, own: &str, target: &str) -> Value {
    if own == target {
        return document;
    }
    fn walk(value: &mut Value, from: &str, to: &str) {
        match value {
            Value::String(s) if s.starts_with(from) => *s = format!("{to}{}", &s[from.len()..]),
            Value::Array(items) => items.iter_mut().for_each(|v| walk(v, from, to)),
            Value::Object(map) => map.values_mut().for_each(|v| walk(v, from, to)),
            _ => {}
        }
    }
    walk(
        &mut document,
        &format!("Scene.{own}."),
        &format!("Scene.{target}."),
    );
    document["_id"] = json!(target);
    document
}

/// 16 hex digits hashing a document's data (without flags).
fn content_hash(doc: &Map<String, Value>) -> String {
    let mut data = doc.clone();
    data.remove("flags");
    format!("{:016x}", fnv(Value::Object(data).to_string().as_bytes()))
}

/// FNV-1a, 64 bits: stable across runs and builds.
pub(super) fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// What an earlier send left in scene `old` that `new` no longer has, as
/// UUIDs below the scene (`Wall.<id>`): walls, lights and regions that are
/// gone or changed (removed before sending), and levels that are gone
/// (removed after). Only documents MapSloth marked count, unless `adopt`:
/// then the scene wasn't sent by MapSloth, and all of them count.
pub(super) fn stale(old: &Value, new: &Value, adopt: bool) -> (Vec<String>, Vec<String>) {
    let (mut before, mut after) = (Vec::new(), Vec::new());
    for (collection, kind) in COLLECTIONS {
        let sent: HashMap<&str, &str> = new[collection]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| Some((d["_id"].as_str()?, d["flags"][SCOPE]["hash"].as_str()?)))
            .collect();
        for doc in old[collection].as_array().into_iter().flatten() {
            let Some(id) = doc["_id"].as_str() else {
                continue;
            };
            let hash = match doc["flags"][SCOPE]["hash"].as_str() {
                Some(hash) => hash,
                // Tiles added in Foundry are never touched (ADR-0084).
                None if collection == "tiles" => continue,
                // Never a match: replaced (levels with our id: updated).
                None if adopt => "",
                None => continue,
            };
            let uuid = format!("{kind}.{id}");
            match sent.get(id) {
                None if collection == "levels" => after.push(uuid),
                None => before.push(uuid),
                // A level is updated in place (it holds the others).
                Some(h) if *h != hash && collection != "levels" => before.push(uuid),
                Some(_) => {}
            }
        }
    }
    (before, after)
}

/// Every string in `scene` (its image sources among them).
pub(super) fn sources(scene: &Value) -> HashSet<String> {
    fn walk(value: &Value, out: &mut HashSet<String>) {
        match value {
            Value::String(s) => {
                out.insert(s.clone());
            }
            Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            Value::Object(map) => map.values().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut out = HashSet::new();
    walk(scene, &mut out);
    out
}

/// Replaces image source `from` by `to` wherever `document` names it.
pub(super) fn rename_source(document: &mut Value, from: &str, to: &str) {
    match document {
        Value::String(s) if s == from => *s = to.to_string(),
        Value::Array(items) => items.iter_mut().for_each(|v| rename_source(v, from, to)),
        Value::Object(map) => map.values_mut().for_each(|v| rename_source(v, from, to)),
        _ => {}
    }
}
