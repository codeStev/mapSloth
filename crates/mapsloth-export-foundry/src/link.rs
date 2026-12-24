//! Sending a scene straight into a running Foundry world through the
//! Foundry REST API relay (ADR-0073).

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use image::{
    ExtendedColorType, ImageEncoder, RgbaImage,
    codecs::{jpeg::JpegEncoder, webp::WebPEncoder},
    imageops,
};
use mapsloth_application::{
    bake::{LevelBake, SeparateArt},
    ports::DecodedImage,
};
use mapsloth_domain::{door::DoorSound, scene::Scene};
use mapsloth_plugin_api::{
    Connection, Destination, DoorSoundFiles, Exporter, LinkError, SceneState, Sent, VttFolder,
    VttLink, VttScene, VttStructure, World,
};
use rustls::crypto::ring;
use serde_json::{Map, Value, json};
use ureq::{
    Agent, Body,
    http::Response,
    tls::{Certificate, RootCerts, TlsConfig, TlsProvider},
};

use crate::{
    FoundryExporter, image_src, package,
    scene::{doc_id, initial_level},
};

/// The flag scope marking what MapSloth wrote into a scene.
const SCOPE: &str = "mapsloth";

/// Embedded collections MapSloth writes, with their Foundry document
/// names (for UUIDs).
const COLLECTIONS: [(&str, &str); 5] = [
    ("levels", "Level"),
    ("walls", "Wall"),
    ("lights", "AmbientLight"),
    ("regions", "Region"),
    ("tiles", "Tile"),
];

/// Sends scenes into a Foundry v14 world through the REST API relay.
#[derive(Default, Clone)]
pub struct FoundryVttLink {
    roots: Option<Roots>,
}

/// The certificates (DER) a relay's certificate may lead to, asked for
/// with each connection (ADR-0111).
pub type Roots = Arc<dyn Fn() -> Vec<Vec<u8>> + Send + Sync>;

impl FoundryVttLink {
    /// Trusts `roots` instead of asking the system's verifier.
    pub fn with_roots(roots: Roots) -> Self {
        Self { roots: Some(roots) }
    }
}

impl VttLink for FoundryVttLink {
    fn id(&self) -> &str {
        "foundry"
    }

    fn name(&self) -> &str {
        "Foundry VTT"
    }

    fn exporter(&self) -> &dyn Exporter {
        &FoundryExporter
    }

    fn worlds(&self, connection: &Connection) -> Result<Vec<World>, LinkError> {
        let answer = Relay::new(connection, self.roots.as_ref()).get("/clients", &[])?;
        Ok(answer["clients"]
            .as_array()
            .map(|clients| clients.iter().filter_map(world).collect())
            .unwrap_or_default())
    }

    fn scene_id(&self, scene: &Scene) -> String {
        doc_id(scene.id.0)
    }

    fn scene_state(
        &self,
        connection: &Connection,
        world: &World,
        id: &str,
    ) -> Result<SceneState, LinkError> {
        Ok(
            match Relay::new(connection, self.roots.as_ref()).scene(world, id)? {
                None => SceneState::Missing,
                Some(scene) if sent_by_mapsloth(&scene) => SceneState::Sent,
                Some(_) => SceneState::Other,
            },
        )
    }

    fn structure(&self, connection: &Connection, world: &World) -> Result<VttStructure, LinkError> {
        let answer = Relay::new(connection, self.roots.as_ref()).get(
            "/structure",
            &[
                ("clientId", &world.id),
                ("types", "Scene"),
                ("recursive", "true"),
                ("recursiveDepth", "20"),
            ],
        )?;
        Ok(structure(&answer["data"]))
    }

    fn create_folder(
        &self,
        connection: &Connection,
        world: &World,
        name: &str,
        parent: Option<&VttFolder>,
    ) -> Result<VttFolder, LinkError> {
        let mut body = json!({ "name": name, "folderType": "Scene" });
        if let Some(parent) = parent {
            body["parentFolderId"] = json!(parent.id);
        }
        let answer =
            Relay::new(connection, self.roots.as_ref()).post("/create-folder", world, &body)?;
        let id = answer["data"]["id"]
            .as_str()
            .ok_or_else(|| LinkError::Remote("the relay sent no folder id".into()))?;
        let mut path = parent.map(|p| p.path.clone()).unwrap_or_default();
        path.push(name.to_string());
        Ok(VttFolder {
            path,
            id: id.to_string(),
        })
    }

    fn door_sound(
        &self,
        connection: &Connection,
        world: &str,
        sound: DoorSound,
    ) -> Result<DoorSoundFiles, LinkError> {
        let relay = Relay::new(connection, self.roots.as_ref());
        let (open, close) = door_sound_files(sound);
        // Foundry's own files, fetched by the module in the GM's browser.
        let fetch = |file: &str| {
            let path = format!("sounds/doors/{file}.ogg");
            relay
                .bytes(
                    "/download",
                    &[("clientId", world), ("path", &path), ("format", "raw")],
                )
                .map_err(|e| match e {
                    LinkError::Remote(m) if m.contains("Failed to fetch") => {
                        LinkError::Remote(format!(
                            "the GM's browser couldn't load {path} from Foundry ({m}); \
                         is Foundry open there at an address whose certificate it trusts?"
                        ))
                    }
                    other => other,
                })
        };
        Ok(DoorSoundFiles {
            open: fetch(open)?,
            close: fetch(close)?,
        })
    }

    fn send(
        &self,
        connection: &Connection,
        to: &Destination<'_>,
        scene: &Scene,
        levels: &[LevelBake],
        art: &SeparateArt,
        progress: &mut dyn FnMut(&str),
    ) -> Result<Sent, LinkError> {
        let world = to.world;
        if !supported(&world.version) {
            return Err(LinkError::Remote(format!(
                "“{}” runs Foundry {}; MapSloth sends scenes to Foundry v14 and later",
                world.title, world.version
            )));
        }
        let relay = Relay::new(connection, self.roots.as_ref());
        // Named after the scene (else the map's file).
        let folder = folder_name(if scene.name.trim().is_empty() {
            to.files
        } else {
            &scene.name
        });
        let package = package(
            scene,
            levels,
            art,
            &PathBuf::from(&folder).join(format!("{folder}.json")),
        );
        let id = to.scene.to_string();
        progress("Checking the scene in Foundry…");
        let existing = relay.scene(world, &id)?;
        // Images go as WebP (lossless) or, opaque ones if asked, as JPEG;
        // their file names stay, the scene names them with their content
        // hash (`?v=`), so a changed one shows at once and an unchanged
        // one (the scene names it already) isn't uploaded again (ADR-0079).
        let mut document = package.document;
        // Images live in the world they are sent to (ADR-0079), so they
        // leave with it: `worlds/<world>/scenes/<scene>/`.
        let home = format!("worlds/{}/scenes/{folder}", folder_name(&world.world));
        let known = existing.as_ref().map(sources).unwrap_or_default();
        let total = package.images.len();
        let mut unchanged = 0;
        for (i, (file, image)) in package.images.iter().enumerate() {
            let encoded = encode(image, to.smaller_images)?;
            let file = file.with_extension(encoded.extension);
            let name = file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let src = format!("{home}/{name}?v={:016x}", fnv(&encoded.bytes));
            rename_source(&mut document, &image_src(&file.with_extension("png")), &src);
            if known.contains(&src) {
                unchanged += 1;
                continue;
            }
            progress(&format!("Uploading image {} of {total}…", i + 1));
            relay.upload(world, &home, &name, &encoded)?;
        }
        // The scene list's preview: the level it opens on, small (ADR-0080).
        if let Some(level) = initial_level(levels) {
            let encoded = encode(&thumbnail(&level.baked.image), false)?;
            let name = format!("{folder}-thumb.{}", encoded.extension);
            let src = format!("{home}/{name}?v={:016x}", fnv(&encoded.bytes));
            if !known.contains(&src) {
                progress("Uploading the thumbnail…");
                relay.upload(world, &home, &name, &encoded)?;
            }
            document["thumb"] = json!(src);
        }
        let options = &to.options;
        document["navigation"] = json!(options.navigation);
        if let (Some((center, zoom)), Some(level)) = (options.start_view, levels.first()) {
            let ppc = f64::from(level.baked.pixels_per_cell);
            document["initial"] = json!({
                "x": (center.x * ppc).round(),
                "y": (center.y * ppc).round(),
                "scale": (zoom / ppc * 1000.0).round() / 1000.0,
            });
        }
        let document = retarget(marked(document), &doc_id(scene.id.0), &id);
        // `override` resets what the data leaves out (folder, permissions,
        // navigation, other modules' flags): the scene's own are kept.
        let document = match &existing {
            Some(old) => keep_theirs(old, document),
            None => document,
        };
        let folder = to.folder.map(str::to_string).or_else(|| {
            existing
                .as_ref()
                .and_then(|old| old["folder"].as_str().map(str::to_string))
        });
        // A scene MapSloth didn't send gets all its walls, lights, regions
        // and levels replaced (it has no marks telling ours apart).
        let adopt = existing.as_ref().is_some_and(|s| !sent_by_mapsloth(s));
        let mut removed = 0;
        if let Some(old) = &existing {
            let (before, _) = stale(old, &document, adopt);
            for (i, uuid) in before.iter().enumerate() {
                progress(&format!(
                    "Removing changed walls, lights and regions ({} of {})…",
                    i + 1,
                    before.len()
                ));
                relay.delete(world, &format!("Scene.{id}.{uuid}"))?;
            }
            removed += before.len();
        }
        progress("Sending the scene…");
        relay.post(
            "/create",
            world,
            &json!({
                "entityType": "Scene",
                "keepId": true,
                "override": existing.is_some(),
                "data": match &existing {
                    Some(old) => without_unchanged_tiles(old, document.clone()),
                    None => document.clone(),
                },
            }),
        )?;
        // `create` takes no folder (and `override` drops it): set apart.
        if let Some(place) = folder {
            progress("Putting the scene into its folder…");
            relay.update(world, &format!("Scene.{id}"), &json!({ "folder": place }))?;
        }
        // Levels go last: a scene can't lose its last one.
        if let Some(old) = &existing {
            let (_, after) = stale(old, &document, adopt);
            for uuid in &after {
                relay.delete(world, &format!("Scene.{id}.{uuid}"))?;
            }
            removed += after.len();
        }
        if options.activate {
            progress("Activating the scene for the players…");
            relay.update(world, &format!("Scene.{id}"), &json!({ "active": true }))?;
        }
        Ok(Sent {
            created: existing.is_none(),
            images: total - unchanged,
            unchanged,
            removed,
        })
    }
}

/// The scene folders in the relay's `/structure` answer: each folder is
/// keyed by its name and holds its `id`, `type` and its subfolders (keyed
/// by their names, like it).
fn scene_folders(folders: &Value, parent: &[String], out: &mut Vec<VttFolder>) {
    let Some(folders) = folders.as_object() else {
        return;
    };
    for (name, folder) in folders {
        let (Some(id), Some("Scene")) = (folder["id"].as_str(), folder["type"].as_str()) else {
            continue;
        };
        let mut path = parent.to_vec();
        path.push(name.clone());
        scene_folders(folder, &path, out);
        out.push(VttFolder {
            path,
            id: id.to_string(),
        });
    }
}

/// Foundry's files of door sound `sound` (`CONFIG.Wall.doorSounds`,
/// v14), opening and closing, below `sounds/doors/` without `.ogg`.
fn door_sound_files(sound: DoorSound) -> (&'static str, &'static str) {
    match sound {
        DoorSound::FuturisticFast => ("futuristic/open-fast", "futuristic/close-fast"),
        DoorSound::FuturisticHydraulic => {
            ("futuristic/open-hydraulic", "futuristic/close-hydraulic")
        }
        DoorSound::FuturisticForcefield => {
            ("futuristic/open-forcefield", "futuristic/close-forcefield")
        }
        DoorSound::Industrial => ("industrial/open", "industrial/close"),
        DoorSound::IndustrialCreaky => ("industrial/open-creaky", "industrial/close-creaky"),
        DoorSound::Jail => ("jail/open", "jail/close"),
        DoorSound::JailCreaky => ("jail/open-creaky", "jail/close-creaky"),
        DoorSound::JailHeavy => ("jail/open-heavy", "jail/close-heavy"),
        DoorSound::MagicDoor => ("magic/door-open", "magic/door-close"),
        DoorSound::MagicWall => ("magic/wall-open", "magic/wall-close"),
        DoorSound::Metal => ("metal/open", "metal/close"),
        DoorSound::SlidingMetal => ("shutter/open", "shutter/close"),
        DoorSound::SlidingMetalHeavy => ("metal/heavy-sliding-open", "metal/heavy-sliding-close"),
        DoorSound::SlidingModern => ("sliding/open", "sliding/close"),
        DoorSound::SlidingWood => ("sliding/open-wood", "sliding/close-wood"),
        DoorSound::StoneBasic => ("stone/open", "stone/close"),
        DoorSound::StoneRocky => ("stone/open-rocky", "stone/close-rocky"),
        DoorSound::StoneSandy => ("stone/open-sandy", "stone/close-sandy"),
        DoorSound::WoodBasic => ("wood/open", "wood/close"),
        DoorSound::WoodCreaky => ("wood/open-creaky", "wood/close-creaky"),
        DoorSound::WoodHeavy => ("wood/open-heavy", "wood/close-heavy"),
    }
}

/// A world from the relay's client list.
fn world(client: &Value) -> Option<World> {
    let text = |key: &str| client[key].as_str().unwrap_or_default().to_string();
    Some(World {
        id: client["clientId"].as_str()?.to_string(),
        world: text("worldId"),
        title: text("worldTitle"),
        version: text("foundryVersion"),
        system: text("systemTitle"),
        online: client["isOnline"].as_bool().unwrap_or(false),
    })
}

/// Whether MapSloth's scene data fits Foundry `version` (v14 and later:
/// Scene Levels, ADR-0044).
fn supported(version: &str) -> bool {
    version
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
        .is_some_and(|major| major >= 14)
}

/// A folder name safe in Foundry's user data: letters, digits, `-`, `_`;
/// German umlauts and ß are written out (`ü` → `ue`), anything else
/// becomes `-`.
fn folder_name(name: &str) -> String {
    let safe: String = name
        .trim()
        .chars()
        .flat_map(|c| {
            let spelled: &[char] = match c {
                'ä' => &['a', 'e'],
                'ö' => &['o', 'e'],
                'ü' => &['u', 'e'],
                'Ä' => &['A', 'e'],
                'Ö' => &['O', 'e'],
                'Ü' => &['U', 'e'],
                'ß' => &['s', 's'],
                c if c.is_ascii_alphanumeric() || c == '-' || c == '_' => {
                    return vec![c];
                }
                _ => &['-'],
            };
            spelled.to_vec()
        })
        .collect();
    let safe = safe.trim_matches('-').to_string();
    if safe.is_empty() { "map".into() } else { safe }
}

/// The scene data marked as MapSloth's (ADR-0073): every embedded
/// document carries `flags.mapsloth.hash`, a hash of its data; walls and
/// lights without an id get one from that hash, so unchanged ones keep it.
fn marked(mut document: Value) -> Value {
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
fn keep_theirs(old: &Value, mut document: Value) -> Value {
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
fn without_unchanged_tiles(old: &Value, mut document: Value) -> Value {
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
fn sent_by_mapsloth(scene: &Value) -> bool {
    !scene["flags"][SCOPE].is_null()
}

/// `document` with scene id `own` replaced by `target`: its `_id` and the
/// teleport destinations naming it (`Scene.<id>.Region.…`).
fn retarget(mut document: Value, own: &str, target: &str) -> Value {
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

/// A world's scene folders and scenes from the relay's `/structure`
/// answer: scenes at the top level under `entities.scenes`, the others in
/// their folder's `entities`.
fn structure(data: &Value) -> VttStructure {
    let mut out = VttStructure::default();
    scene_folders(&data["folders"], &[], &mut out.folders);
    out.folders.sort();
    let mut add = |entities: &Value, folder: Option<&str>| {
        for e in entities.as_array().into_iter().flatten() {
            if let (Some(id), Some(name)) = (e["id"].as_str(), e["name"].as_str()) {
                out.scenes.push(VttScene {
                    id: id.into(),
                    name: name.into(),
                    folder: folder.map(Into::into),
                });
            }
        }
    };
    add(&data["entities"]["scenes"], None);
    fn folder_entities<'a>(folders: &'a Value, out: &mut Vec<(&'a str, &'a Value)>) {
        for folder in folders.as_object().into_iter().flat_map(|f| f.values()) {
            if let Some(id) = folder["id"].as_str() {
                out.push((id, &folder["entities"]));
                folder_entities(folder, out);
            }
        }
    }
    let mut inside = Vec::new();
    folder_entities(&data["folders"], &mut inside);
    for (id, entities) in inside {
        add(entities, Some(id));
    }
    out.scenes.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// 16 hex digits hashing a document's data (without flags).
fn content_hash(doc: &Map<String, Value>) -> String {
    let mut data = doc.clone();
    data.remove("flags");
    format!("{:016x}", fnv(Value::Object(data).to_string().as_bytes()))
}

/// FNV-1a, 64 bits: stable across runs and builds.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// What an earlier send left in scene `old` that `new` no longer has, as
/// UUIDs below the scene (`Wall.<id>`): walls, lights and regions that are
/// gone or changed (removed before sending), and levels that are gone
/// (removed after). Only documents MapSloth marked count, unless `adopt`:
/// then the scene wasn't sent by MapSloth, and all of them count.
fn stale(old: &Value, new: &Value, adopt: bool) -> (Vec<String>, Vec<String>) {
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

/// An image encoded for sending.
struct Encoded {
    bytes: Vec<u8>,
    extension: &'static str,
    mime: &'static str,
}

/// `image` as lossless WebP, or as JPEG if `smaller` and it is opaque
/// (ADR-0079: about a fifth of the size; transparent ones keep their
/// alpha in WebP).
fn encode(image: &DecodedImage, smaller: bool) -> Result<Encoded, LinkError> {
    let failed = |e: image::ImageError| LinkError::Encode(e.to_string());
    let (pixels, _) = image.rgba.as_chunks::<4>();
    let opaque = pixels.iter().all(|p| p[3] == u8::MAX);
    let mut bytes = Vec::new();
    if smaller && opaque {
        let rgb: Vec<u8> = pixels.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY)
            .write_image(&rgb, image.width, image.height, ExtendedColorType::Rgb8)
            .map_err(failed)?;
        return Ok(Encoded {
            bytes,
            extension: "jpg",
            mime: "image/jpeg",
        });
    }
    if image.rgba.len() != image.width as usize * image.height as usize * 4 {
        return Err(LinkError::Encode(
            "image size doesn't match its pixels".into(),
        ));
    }
    WebPEncoder::new_lossless(&mut bytes)
        .write_image(
            &image.rgba,
            image.width,
            image.height,
            ExtendedColorType::Rgba8,
        )
        .map_err(failed)?;
    Ok(Encoded {
        bytes,
        extension: "webp",
        mime: "image/webp",
    })
}

/// The scene list's preview of `image`: 400 pixels wide at most.
fn thumbnail(image: &DecodedImage) -> DecodedImage {
    const WIDTH: u32 = 400;
    let Some(rgba) = RgbaImage::from_raw(image.width, image.height, image.rgba.clone()) else {
        return image.clone();
    };
    if image.width <= WIDTH {
        return image.clone();
    }
    let height = (u64::from(image.height) * u64::from(WIDTH) / u64::from(image.width)).max(1);
    let small = imageops::resize(
        &rgba,
        WIDTH,
        u32::try_from(height).unwrap_or(1),
        imageops::FilterType::Triangle,
    );
    DecodedImage {
        width: small.width(),
        height: small.height(),
        rgba: small.into_raw(),
    }
}

/// JPEG quality of *Smaller images*: artefacts hardly show on a map.
const JPEG_QUALITY: u8 = 88;

/// Every string in `scene` (its image sources among them).
fn sources(scene: &Value) -> HashSet<String> {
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
fn rename_source(document: &mut Value, from: &str, to: &str) {
    match document {
        Value::String(s) if s == from => *s = to.to_string(),
        Value::Array(items) => items.iter_mut().for_each(|v| rename_source(v, from, to)),
        Value::Object(map) => map.values_mut().for_each(|v| rename_source(v, from, to)),
        _ => {}
    }
}

/// Standard base64 with padding.
fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(DIGITS[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Requests to the relay: JSON in and out, the key in a header, errors as
/// [`LinkError`]s.
struct Relay<'a> {
    agent: Agent,
    connection: &'a Connection,
}

/// The largest answer read (a scene with all its walls).
const ANSWER_LIMIT: u64 = 256 * 1024 * 1024;

impl<'a> Relay<'a> {
    // ring, not aws-lc-rs (ADR-0073): no C toolchain, no OpenSSL license.
    // rustls deprecates it for lacking post-quantum key exchange, which a
    // relay connection doesn't need.
    #[allow(deprecated)]
    fn new(connection: &'a Connection, roots: Option<&Roots>) -> Self {
        let certs = roots.map_or(RootCerts::PlatformVerifier, |roots| {
            roots()
                .iter()
                .map(|der| Certificate::from_der(der).to_owned())
                .collect::<Vec<_>>()
                .into()
        });
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(certs)
            .unversioned_rustls_crypto_provider(Arc::new(ring::default_provider()))
            .build();
        let agent = Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(300)))
            .build()
            .into();
        Self { agent, connection }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.connection.url.trim_end_matches('/'))
    }

    fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, LinkError> {
        let mut request = self
            .agent
            .get(self.url(path))
            .header("x-api-key", &self.connection.key);
        for (k, v) in query {
            request = request.query(*k, *v);
        }
        answer(request.call())
    }

    fn post(&self, path: &str, world: &World, body: &Value) -> Result<Value, LinkError> {
        answer(
            self.agent
                .post(self.url(path))
                .header("x-api-key", &self.connection.key)
                .header("content-type", "application/json")
                .query("clientId", &world.id)
                .send(body.to_string()),
        )
    }

    /// Writes `encoded` as `<path>/<name>` into the user data, replacing
    /// a file of that name.
    fn upload(
        &self,
        world: &World,
        path: &str,
        name: &str,
        encoded: &Encoded,
    ) -> Result<Value, LinkError> {
        self.post(
            "/upload",
            world,
            &json!({
                "path": path,
                "filename": name,
                "source": "data",
                "mimeType": encoded.mime,
                "overwrite": true,
                "fileData": format!("data:{};base64,{}", encoded.mime, base64(&encoded.bytes)),
            }),
        )
    }

    /// A relay answer that is a file (`format=raw`), or why not: errors
    /// come as JSON.
    fn bytes(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<u8>, LinkError> {
        let mut request = self
            .agent
            .get(self.url(path))
            .header("x-api-key", &self.connection.key);
        for (k, v) in query {
            request = request.query(*k, *v);
        }
        let mut response = request
            .call()
            .map_err(|e| LinkError::Connect(e.to_string()))?;
        let status = response.status().as_u16();
        let json = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("json"));
        let body = response
            .body_mut()
            .with_config()
            .limit(ANSWER_LIMIT)
            .read_to_vec()
            .map_err(|e| LinkError::Connect(e.to_string()))?;
        if (200..300).contains(&status) && !json {
            return Ok(body);
        }
        let value: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let message = value["error"]
            .as_str()
            .map_or_else(|| format!("HTTP {status}"), str::to_string);
        Err(match status {
            401 | 403 => LinkError::Refused(message),
            _ => LinkError::Remote(message),
        })
    }

    /// Changes fields of document `uuid` (`PUT /update`).
    fn update(&self, world: &World, uuid: &str, data: &Value) -> Result<Value, LinkError> {
        answer(
            self.agent
                .put(self.url("/update"))
                .header("x-api-key", &self.connection.key)
                .header("content-type", "application/json")
                .query("clientId", &world.id)
                .query("uuid", uuid)
                .send(json!({ "data": data }).to_string()),
        )
    }

    fn delete(&self, world: &World, uuid: &str) -> Result<Value, LinkError> {
        answer(
            self.agent
                .delete(self.url("/delete"))
                .header("x-api-key", &self.connection.key)
                .query("clientId", &world.id)
                .query("uuid", uuid)
                .call(),
        )
    }

    /// Scene `id` in `world`, if it is there.
    fn scene(&self, world: &World, id: &str) -> Result<Option<Value>, LinkError> {
        match self.get("/scene", &[("clientId", &world.id), ("sceneId", id)]) {
            Ok(answer) => Ok(match answer["data"].clone() {
                Value::Array(mut scenes) if !scenes.is_empty() => Some(scenes.swap_remove(0)),
                Value::Object(scene) => Some(Value::Object(scene)),
                _ => None,
            }),
            Err(LinkError::Remote(e)) if e.contains("not found") => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// The JSON of a relay answer, or why it failed.
fn answer(result: Result<Response<Body>, ureq::Error>) -> Result<Value, LinkError> {
    let mut response = result.map_err(|e| LinkError::Connect(e.to_string()))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .with_config()
        .limit(ANSWER_LIMIT)
        .read_to_string()
        .map_err(|e| LinkError::Connect(e.to_string()))?;
    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let error = value["error"]
        .as_str()
        .map(str::to_string)
        .or_else(|| (value["success"] == json!(false)).then(|| "it reported a failure".into()));
    match (status, error) {
        (401 | 403, e) => Err(LinkError::Refused(
            e.unwrap_or_else(|| format!("HTTP {status}")),
        )),
        (_, Some(e)) => Err(LinkError::Remote(e)),
        (200..=299, None) => Ok(value),
        (_, None) => Err(LinkError::Remote(format!(
            "HTTP {status}: {}",
            text.chars().take(200).collect::<String>()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_scene_folders_are_read_from_the_structure() {
        // As the relay (3.4.1) answers.
        let folders = json!({
            "Campaign": {
                "id": "a", "uuid": "Folder.a", "type": "Scene",
                "Act 1": { "id": "b", "uuid": "Folder.b", "type": "Scene",
                    "Town": { "id": "c", "uuid": "Folder.c", "type": "Scene" } }
            },
            "Heroes": { "id": "d", "uuid": "Folder.d", "type": "Actor" }
        });
        let mut out = Vec::new();
        scene_folders(&folders, &[], &mut out);
        out.sort();
        let labels: Vec<(String, &str)> = out.iter().map(|f| (f.label(), f.id.as_str())).collect();
        assert_eq!(
            labels,
            [
                ("Campaign".to_string(), "a"),
                ("Campaign / Act 1".to_string(), "b"),
                ("Campaign / Act 1 / Town".to_string(), "c"),
            ]
        );
    }

    #[test]
    fn every_door_sound_has_its_foundry_files() {
        let mut seen = HashSet::new();
        for sound in DoorSound::ALL {
            let (open, close) = door_sound_files(sound);
            assert_ne!(open, close, "{sound:?}");
            assert!(seen.insert(open), "{sound:?} opens like another");
        }
        assert_eq!(
            door_sound_files(DoorSound::WoodBasic),
            ("wood/open", "wood/close")
        );
    }

    /// Fetches a door sound through the relay: set `MAPSLOTH_RELAY_URL`,
    /// `MAPSLOTH_RELAY_KEY_FILE`, `MAPSLOTH_RELAY_CLIENT` (an open world)
    /// and run with `--ignored`.
    #[test]
    #[ignore = "needs a relay and an open world"]
    fn a_door_sound_comes_through_the_relay() {
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
        let connection = Connection {
            url: env("MAPSLOTH_RELAY_URL"),
            key: std::fs::read_to_string(env("MAPSLOTH_RELAY_KEY_FILE"))
                .unwrap()
                .trim()
                .to_string(),
        };
        let files = FoundryVttLink::default()
            .door_sound(
                &connection,
                &env("MAPSLOTH_RELAY_CLIENT"),
                DoorSound::WoodCreaky,
            )
            .unwrap();
        assert_eq!(&files.open[..4], b"OggS");
        assert_eq!(&files.close[..4], b"OggS");
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0x00]), "//4A");
    }

    #[test]
    fn only_foundry_14_and_later_is_sent_to() {
        assert!(supported("14.367"));
        assert!(supported("15"));
        assert!(!supported("13.351"));
        assert!(!supported(""));
    }

    #[test]
    fn folders_are_safe_names() {
        assert_eq!(folder_name("Old Mill (v2)"), "Old-Mill--v2");
        assert_eq!(folder_name("../.."), "map");
        assert_eq!(folder_name("tower_1"), "tower_1");
        assert_eq!(folder_name("Mühle und Furt"), "Muehle-und-Furt");
        assert_eq!(folder_name("Große Öde"), "Grosse-Oede");
    }

    fn scene(walls: Value, lights: Value, levels: Value) -> Value {
        json!({ "_id": "scene", "walls": walls, "lights": lights, "levels": levels, "regions": [] })
    }

    #[test]
    fn documents_are_marked_and_unchanged_ones_keep_their_ids() {
        let wall = json!({ "c": [0, 0, 100, 0] });
        let a = marked(scene(
            json!([wall, wall, { "c": [0, 0, 0, 100] }]),
            json!([{ "x": 5 }]),
            json!([{ "_id": "level1", "name": "Ground" }]),
        ));
        let ids: Vec<&str> = a["walls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w["_id"].as_str().unwrap())
            .collect();
        // Doubled walls still get distinct ids, all 16 hex digits.
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 3);
        assert!(ids.iter().all(|i| i.len() == 16));
        assert_eq!(a["levels"][0]["_id"], "level1");
        assert!(a["levels"][0]["flags"][SCOPE]["hash"].is_string());
        assert_eq!(a["flags"][SCOPE]["export"], 1);
        // The same data marks the same way.
        let b = marked(scene(
            json!([wall, wall, { "c": [0, 0, 0, 100] }]),
            json!([{ "x": 5 }]),
            json!([{ "_id": "level1", "name": "Ground" }]),
        ));
        assert_eq!(a, b);
    }

    #[test]
    fn stale_documents_are_ours_that_are_gone_or_changed() {
        let old = marked(scene(
            json!([{ "c": [0, 0, 100, 0] }, { "c": [0, 0, 0, 100] }]),
            json!([{ "x": 5 }]),
            json!([{ "_id": "level1", "name": "Ground" }, { "_id": "level2", "name": "Roof" }]),
        ));
        // Someone drew a wall in Foundry: not ours, never removed.
        let mut old = old;
        old["walls"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "_id": "drawnInFoundry01", "c": [1, 1, 2, 2] }));
        let new = marked(scene(
            json!([{ "c": [0, 0, 100, 0] }]),
            json!([{ "x": 6 }]),
            json!([{ "_id": "level1", "name": "Ground floor" }]),
        ));
        let (before, after) = stale(&old, &new, false);
        let gone_wall = format!("Wall.{}", old["walls"][1]["_id"].as_str().unwrap());
        let changed_light = format!("AmbientLight.{}", old["lights"][0]["_id"].as_str().unwrap());
        assert_eq!(before, vec![gone_wall, changed_light]);
        // The renamed level is updated in place; the gone one goes last.
        assert_eq!(after, vec!["Level.level2".to_string()]);
    }

    #[test]
    fn tiles_the_gm_changed_stay_until_their_object_changes() {
        let tile = |x: i64| json!({ "x": x, "y": 0, "width": 100, "height": 100, "hidden": true });
        let mut old = marked(json!({ "tiles": [tile(0), tile(100)] }));
        // Revealed in play: Foundry's copy differs, its mark stays.
        old["tiles"][0]["hidden"] = json!(false);
        // Drawn in Foundry: no mark.
        old["tiles"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "_id": "theirTile0000001", "x": 5 }));
        // Sent again: the first unchanged, the second moved in MapSloth.
        let new = marked(json!({ "tiles": [tile(0), tile(300)] }));
        for adopt in [false, true] {
            let (before, _) = stale(&old, &new, adopt);
            let moved = format!("Tile.{}", old["tiles"][1]["_id"].as_str().unwrap());
            assert_eq!(before, vec![moved], "neither the unchanged one nor theirs");
        }
        let posted = without_unchanged_tiles(&old, new.clone());
        let ids: Vec<&str> = posted["tiles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["_id"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids,
            [new["tiles"][1]["_id"].as_str().unwrap()],
            "the unchanged tile isn't sent over the revealed one"
        );
    }

    #[test]
    fn a_scene_mapsloth_did_not_send_has_all_its_documents_replaced() {
        // Imported by hand: nothing marked.
        let old = scene(
            json!([{ "_id": "handWall00000001", "c": [1, 1, 2, 2] }]),
            json!([{ "_id": "handLight0000001", "x": 5 }]),
            json!([{ "_id": "theirLevel000001", "name": "Ground" }]),
        );
        assert!(!sent_by_mapsloth(&old));
        let new = marked(scene(
            json!([{ "c": [0, 0, 100, 0] }]),
            json!([]),
            json!([{ "_id": "level1", "name": "Ground" }]),
        ));
        assert!(sent_by_mapsloth(&new));
        let (before, after) = stale(&old, &new, true);
        assert_eq!(
            before,
            ["Wall.handWall00000001", "AmbientLight.handLight0000001"]
        );
        assert_eq!(after, ["Level.theirLevel000001"]);
        assert_eq!(stale(&old, &new, false), (vec![], vec![]), "else kept");
    }

    #[test]
    fn an_update_keeps_the_scenes_own_settings_and_other_flags() {
        let old = json!({
            "_id": "s", "name": "Old name", "navigation": false,
            "ownership": { "default": 2 }, "folder": "f1",
            "tokens": [{ "_id": "t" }],
            "flags": { "other-module": { "x": 1 }, "mapsloth": { "export": 1 } },
        });
        let new =
            json!({ "_id": "s", "name": "New name", "flags": { "mapsloth": { "export": 1 } } });
        let kept = keep_theirs(&old, new);
        assert_eq!(kept["name"], "New name", "ours win");
        assert_eq!(kept["navigation"], false);
        assert_eq!(kept["ownership"]["default"], 2);
        assert!(kept.get("tokens").is_none(), "merged by the relay");
        assert!(kept.get("folder").is_none(), "set apart");
        assert_eq!(kept["flags"]["other-module"]["x"], 1);
        assert_eq!(kept["flags"]["mapsloth"]["export"], 1);
    }

    #[test]
    fn images_go_as_lossless_webp_and_opaque_ones_smaller_as_jpeg() {
        let image = |alpha| DecodedImage {
            width: 4,
            height: 4,
            rgba: [90, 120, 60, alpha].repeat(16),
        };
        let webp = encode(&image(255), false).unwrap();
        assert_eq!((webp.extension, webp.mime), ("webp", "image/webp"));
        assert_eq!(&webp.bytes[8..12], b"WEBP");
        let jpeg = encode(&image(255), true).unwrap();
        assert_eq!(
            (jpeg.extension, &jpeg.bytes[..2]),
            ("jpg", &[0xff, 0xd8][..])
        );
        // Transparent: keeps its alpha.
        assert_eq!(encode(&image(128), true).unwrap().extension, "webp");
        // The same pixels, the same bytes: the hash names an image.
        assert_eq!(encode(&image(255), false).unwrap().bytes, webp.bytes);
    }

    #[test]
    fn thumbnails_are_400_pixels_wide_at_most_and_keep_their_shape() {
        let image = |width, height| DecodedImage {
            width,
            height,
            rgba: [90, 120, 60, 255].repeat((width * height) as usize),
        };
        let small = thumbnail(&image(1000, 750));
        assert_eq!((small.width, small.height), (400, 300));
        assert_eq!(small.rgba.len(), 400 * 300 * 4);
        assert_eq!(&small.rgba[..4], &[90, 120, 60, 255], "the same colour");
        let narrow = thumbnail(&image(300, 900));
        assert_eq!((narrow.width, narrow.height), (300, 900), "not enlarged");
        let strip = thumbnail(&image(4000, 5));
        assert_eq!((strip.width, strip.height), (400, 1), "never 0 high");
    }

    #[test]
    fn image_sources_are_renamed_wherever_the_scene_names_them() {
        let mut doc = json!({ "levels": [{ "background": { "src": "mapsloth/m/m.png" } }],
            "walls": [{ "animation": { "texture": "mapsloth/m/m.png" } }], "name": "mapsloth/m/m.png x" });
        rename_source(&mut doc, "mapsloth/m/m.png", "mapsloth/m/m.webp?v=1");
        assert_eq!(
            doc["levels"][0]["background"]["src"],
            "mapsloth/m/m.webp?v=1"
        );
        assert_eq!(
            doc["walls"][0]["animation"]["texture"],
            "mapsloth/m/m.webp?v=1"
        );
        assert_eq!(doc["name"], "mapsloth/m/m.png x", "only whole sources");
        assert!(sources(&doc).contains("mapsloth/m/m.webp?v=1"));
    }

    #[test]
    fn another_scene_is_updated_under_its_own_id() {
        let doc = json!({
            "_id": "aaaa000000000001",
            "regions": [{ "behaviors": [{ "system": {
                "destinations": ["Scene.aaaa000000000001.Region.r2"] } }] }],
        });
        let moved = retarget(doc, "aaaa000000000001", "TheirSceneId0001");
        assert_eq!(moved["_id"], "TheirSceneId0001");
        assert_eq!(
            moved["regions"][0]["behaviors"][0]["system"]["destinations"][0],
            "Scene.TheirSceneId0001.Region.r2"
        );
    }

    #[test]
    fn the_structure_lists_scenes_at_the_top_and_in_folders() {
        // As the relay (3.4.1) answers.
        let data = json!({
            "folders": { "Probe": { "id": "f1", "uuid": "Folder.f1", "type": "Scene",
                "Inner": { "id": "f2", "uuid": "Folder.f2", "type": "Scene",
                    "entities": [{ "uuid": "Scene.s1", "name": "Crypt", "id": "s1", "type": "Scene" }] } } },
            "entities": { "scenes": [{ "uuid": "Scene.s2", "name": "Alley", "id": "s2", "type": "Scene" }] }
        });
        let s = structure(&data);
        let folders: Vec<String> = s.folders.iter().map(VttFolder::label).collect();
        assert_eq!(folders, ["Probe", "Probe / Inner"]);
        let scenes: Vec<(&str, Option<&str>)> = s
            .scenes
            .iter()
            .map(|s| (s.name.as_str(), s.folder.as_deref()))
            .collect();
        assert_eq!(scenes, [("Alley", None), ("Crypt", Some("f2"))]);
    }

    #[test]
    fn clients_become_worlds() {
        let w = world(&json!({
            "clientId": "fvtt_1", "worldId": "dev", "worldTitle": "Dev",
            "foundryVersion": "14.367", "systemTitle": "D&D", "isOnline": true
        }))
        .unwrap();
        assert_eq!(
            (w.id.as_str(), w.title.as_str(), w.online),
            ("fvtt_1", "Dev", true)
        );
        assert!(world(&json!({ "worldId": "x" })).is_none());
    }

    /// Sends a scene to a real relay, changes it, sends it again, and
    /// removes it. Runs only when asked (`cargo test -- --ignored`) with
    /// `MAPSLOTH_RELAY_URL`, `MAPSLOTH_RELAY_KEY_FILE` and
    /// `MAPSLOTH_RELAY_CLIENT` (a test world's client id) set.
    /// Tiles against a real world (ADR-0084): a revealed tile stays revealed
    /// on a re-send until its object changes; a tile drawn in Foundry stays.
    /// Needs the variables of
    /// [`a_scene_is_sent_updated_and_keeps_what_was_added_in_foundry`].
    #[test]
    #[ignore = "needs a Foundry world behind a REST API relay"]
    fn tiles_keep_what_the_gm_did_in_a_real_world() {
        use mapsloth_application::{
            bake::Baked,
            tiles::{Tile, TileImage},
        };
        use mapsloth_domain::{
            geometry::Point,
            id::{ObjectId, SceneId},
            level::LevelInfo,
            scene::Grid,
        };
        use mapsloth_plugin_api::SceneOptions;
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
        let connection = Connection {
            url: env("MAPSLOTH_RELAY_URL"),
            key: std::fs::read_to_string(env("MAPSLOTH_RELAY_KEY_FILE"))
                .unwrap()
                .trim()
                .to_string(),
        };
        let link = FoundryVttLink::default();
        let world = link
            .worlds(&connection)
            .unwrap()
            .into_iter()
            .find(|w| w.id == env("MAPSLOTH_RELAY_CLIENT"))
            .expect("the test world is connected");
        assert!(world.online, "open the test world as GM");
        let scene = Scene::new(
            SceneId(0x5eed_0000_7e57_0002),
            "MapSloth tile test",
            Grid::default(),
            Point::new(6.0, 4.0),
            vec![],
        );
        let levels = vec![LevelBake {
            info: LevelInfo::ground(),
            baked: Baked {
                image: DecodedImage {
                    width: 600,
                    height: 400,
                    rgba: [60, 70, 60, 255].repeat(600 * 400),
                },
                pixels_per_cell: 100,
                missing: Vec::new(),
            },
            foreground: None,
        }];
        let art = |x: f64| SeparateArt {
            tiles: vec![Tile {
                object: ObjectId(1),
                level: LevelInfo::ground().id,
                key: "chest".into(),
                center: Point::new(x, 2.0),
                size: Point::new(1.0, 1.0),
                rotation: 0.0,
                mirror: false,
                alpha: 1.0,
                hidden: true,
                sort: 0,
            }],
            tile_images: vec![TileImage {
                key: "chest".into(),
                image: DecodedImage {
                    width: 4,
                    height: 4,
                    rgba: [200, 150, 50, 255].repeat(16),
                },
            }],
            ..SeparateArt::default()
        };
        let id = doc_id(scene.id.0);
        let to = Destination {
            world: &world,
            scene: &id,
            folder: None,
            files: "tile-test",
            smaller_images: false,
            options: SceneOptions::default(),
        };
        let relay = Relay::new(&connection, None);
        let tiles = || relay.scene(&world, &id).unwrap().unwrap()["tiles"].clone();
        let send = |art: &SeparateArt| {
            link.send(&connection, &to, &scene, &levels, art, &mut |_| {})
                .unwrap()
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            send(&art(2.0));
            let sent = tiles();
            assert_eq!(sent.as_array().unwrap().len(), 1);
            assert_eq!(sent[0]["hidden"], true);
            assert_eq!(
                (sent[0]["x"].as_f64(), sent[0]["width"].as_f64()),
                (Some(150.0), Some(100.0))
            );
            assert!(
                sent[0]["texture"]["src"]
                    .as_str()
                    .unwrap()
                    .contains("-tile-chest.webp?v=")
            );
            let ours = sent[0]["_id"].as_str().unwrap().to_string();
            // The GM reveals it and draws a tile of their own.
            relay
                .update(
                    &world,
                    &format!("Scene.{id}.Tile.{ours}"),
                    &json!({ "hidden": false }),
                )
                .unwrap();
            relay
                .post(
                    "/canvas/tiles",
                    &world,
                    &json!({ "sceneId": id, "data": {
                        "texture": { "src": "icons/svg/chest.svg" },
                        "x": 400, "y": 100, "width": 100, "height": 100 } }),
                )
                .unwrap();
            // Sent again, unchanged: still revealed, theirs still there.
            send(&art(2.0));
            let again = tiles();
            assert_eq!(again.as_array().unwrap().len(), 2, "{again}");
            let mine = again
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["_id"] == ours.as_str())
                .unwrap();
            assert_eq!(mine["hidden"], false, "the reveal stays");
            // Moved in MapSloth: replaced, hidden again; theirs stays.
            send(&art(3.0));
            let moved = tiles();
            let moved = moved.as_array().unwrap();
            assert_eq!(moved.len(), 2, "{moved:?}");
            let new = moved.iter().find(|t| !t["flags"][SCOPE].is_null()).unwrap();
            assert_ne!(new["_id"], ours.as_str());
            assert_eq!(
                (new["hidden"].clone(), new["x"].as_f64()),
                (json!(true), Some(250.0))
            );
            assert!(
                moved
                    .iter()
                    .any(|t| t["texture"]["src"] == "icons/svg/chest.svg")
            );
        }));
        let cleanup = answer(
            relay
                .agent
                .delete(relay.url("/scene"))
                .header("x-api-key", &connection.key)
                .query("clientId", &world.id)
                .query("sceneId", &id)
                .call(),
        );
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
        cleanup.unwrap();
    }

    #[test]
    #[ignore = "needs a Foundry world behind a REST API relay"]
    fn a_scene_is_sent_updated_and_keeps_what_was_added_in_foundry() {
        use mapsloth_application::bake::Baked;
        use mapsloth_domain::{
            light::{LightAnimation, LightAnimationKind},
            wall::{OneWay, Proximity, ProximityMode},
        };
        use mapsloth_plugin_api::SceneOptions;

        use mapsloth_domain::{
            color::Color,
            door::{Door, DoorAnimation, DoorKind, DoorState},
            geometry::Point,
            id::{DoorId, LightId, SceneId, WallId},
            level::LevelInfo,
            light::Light,
            opaque::Opaque,
            scene::Grid,
            wall::{Blocking, Wall},
        };

        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
        let connection = Connection {
            url: env("MAPSLOTH_RELAY_URL"),
            key: std::fs::read_to_string(env("MAPSLOTH_RELAY_KEY_FILE"))
                .unwrap()
                .trim()
                .to_string(),
        };
        let link = FoundryVttLink::default();
        let world = link
            .worlds(&connection)
            .unwrap()
            .into_iter()
            .find(|w| w.id == env("MAPSLOTH_RELAY_CLIENT"))
            .expect("the test world is connected");
        assert!(world.online, "open the test world as GM");

        let wall = |id: u128, a: (f64, f64), b: (f64, f64)| Wall {
            id: WallId(id),
            points: vec![Point::new(a.0, a.1), Point::new(b.0, b.1)],
            blocks: Blocking::WALL,
            levels: Vec::new(),
            style: None,
            thickness: None,
            one_way: None,
            proximity: None,
            opaque: Opaque::default(),
        };
        let mut scene = Scene::new(
            SceneId(0x5eed_0000_7e57_0001),
            "MapSloth link test",
            Grid::default(),
            Point::new(8.0, 6.0),
            vec![],
        );
        scene.walls = vec![
            wall(1, (1.0, 1.0), (7.0, 1.0)),
            wall(2, (7.0, 1.0), (7.0, 5.0)),
        ];
        scene.lights.push(Light {
            id: LightId(1),
            position: Point::new(4.0, 3.0),
            bright: 2.0,
            dim: 4.0,
            color: Color::rgb(255, 200, 140),
            intensity: 0.5,
            on: true,
            angle: 360.0,
            rotation: 0.0,
            levels: Vec::new(),
            // Foundry has to accept what MapSloth adds (ADR-0082, ADR-0083).
            animation: Some(LightAnimation::new(LightAnimationKind::Flame)),
            opaque: Opaque::default(),
        });
        // Runs east: blocks from the north.
        scene.walls[0].one_way = Some(OneWay::Left);
        scene.walls[1].proximity = Some(Proximity {
            mode: ProximityMode::Far,
            distance: 1.0,
        });
        scene.doors.push(Door {
            id: DoorId(1),
            wall: WallId(2),
            segment: 0,
            span: (0.25, 0.5),
            kind: DoorKind::Door,
            state: DoorState::Closed,
            art: None,
            animation: DoorAnimation::default(),
            sound: Some(DoorSound::WoodBasic),
            opaque: Opaque::default(),
        });
        scene.walls[0].proximity = Some(Proximity {
            mode: ProximityMode::Near,
            distance: 1.5,
        });
        let (w, h) = (800u32, 600u32);
        let levels = vec![LevelBake {
            info: LevelInfo::ground(),
            baked: Baked {
                image: DecodedImage {
                    width: w,
                    height: h,
                    rgba: [70, 90, 60, 255].repeat((w * h) as usize),
                },
                pixels_per_cell: 100,
                missing: Vec::new(),
            },
            foreground: None,
        }];
        let id = doc_id(scene.id.0);
        let relay = Relay::new(&connection, None);
        let ids = |s: &Value, c: &str| -> Vec<String> {
            s[c].as_array()
                .unwrap()
                .iter()
                .map(|d| d["_id"].as_str().unwrap().to_string())
                .collect()
        };

        let to = Destination {
            world: &world,
            scene: &id,
            folder: None,
            files: "link-test",
            smaller_images: false,
            options: SceneOptions::default(),
        };
        assert_eq!(
            link.scene_state(&connection, &world, &id).unwrap(),
            SceneState::Missing
        );
        let first = link
            .send(
                &connection,
                &to,
                &scene,
                &levels,
                &SeparateArt::default(),
                &mut |_| {},
            )
            .unwrap();
        assert!(first.created);
        assert_eq!(
            link.scene_state(&connection, &world, &id).unwrap(),
            SceneState::Sent
        );
        let sent = relay.scene(&world, &id).unwrap().unwrap();
        assert_eq!(
            ids(&sent, "walls").len(),
            4,
            "one, and three around the door"
        );
        let light = &sent["lights"][0]["config"]["animation"];
        assert_eq!(
            (light["type"].as_str(), light["speed"].as_f64()),
            (Some("flame"), Some(5.0)),
            "Foundry kept the animation"
        );
        let one_way = sent["walls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["dir"] != 0)
            .expect("Foundry kept the one-way wall");
        assert_eq!(
            (
                one_way["sight"].as_f64(),
                one_way["threshold"]["sight"].as_f64()
            ),
            (Some(30.0), Some(7.5)),
            "1.5 cells of 5 ft"
        );
        assert_eq!(one_way["dir"], 1, "kept: blocks from the north");
        let walls = sent["walls"].as_array().unwrap();
        assert!(
            walls
                .iter()
                .any(|w| w["door"] == 1 && w["doorSound"] == "woodBasic"),
            "Foundry kept the door's sound: {walls:?}"
        );
        assert!(
            walls
                .iter()
                .any(|w| w["sight"] == 40 && w["threshold"]["sight"] == 5.0),
            "Foundry kept the far wall"
        );
        let kept_wall = ids(&sent, "walls")[0].clone();
        // A wall drawn in Foundry, not by MapSloth.
        relay
            .post(
                "/canvas/walls",
                &world,
                &json!({ "sceneId": id, "data": { "c": [100, 500, 700, 500] } }),
            )
            .unwrap();

        // Into a nested folder made for it.
        let parent = link
            .create_folder(&connection, &world, "MapSloth link test", None)
            .unwrap();
        let child = link
            .create_folder(&connection, &world, "Nested", Some(&parent))
            .unwrap();
        let folders = link.structure(&connection, &world).unwrap().folders;

        // One wall gone, the light moved.
        scene.walls.truncate(1);
        scene.doors.clear();
        scene.lights[0].position = Point::new(2.0, 2.0);
        let second = link
            .send(
                &connection,
                &Destination {
                    folder: Some(&child.id),
                    ..to
                },
                &scene,
                &levels,
                &SeparateArt::default(),
                &mut |_| {},
            )
            .unwrap();
        let updated = relay.scene(&world, &id).unwrap().unwrap();
        let listed = link.structure(&connection, &world).unwrap().scenes;
        // Changed in Foundry, then sent again without a folder: both stay;
        // the send's own options (navigation, start view) are written.
        relay
            .update(
                &world,
                &format!("Scene.{id}"),
                &json!({ "navName": "Named in Foundry" }),
            )
            .unwrap();
        let options = SceneOptions {
            navigation: false,
            activate: false,
            start_view: Some((Point::new(2.0, 3.0), 50.0)),
        };
        link.send(
            &connection,
            &Destination { options, ..to },
            &scene,
            &levels,
            &SeparateArt::default(),
            &mut |_| {},
        )
        .unwrap();
        let third = relay.scene(&world, &id).unwrap().unwrap();

        // A scene made by hand in Foundry, then updated with the map.
        let theirs = "MapSlothHand0001";
        relay
            .post(
                "/create",
                &world,
                &json!({ "entityType": "Scene", "keepId": true, "data": {
                    "_id": theirs, "name": "Made by hand",
                    "walls": [{ "_id": "handWall00000001", "c": [0, 0, 50, 50] }] } }),
            )
            .unwrap();
        let state = link.scene_state(&connection, &world, theirs).unwrap();
        let adopted = link
            .send(
                &connection,
                &Destination {
                    scene: theirs,
                    smaller_images: true,
                    ..to
                },
                &scene,
                &levels,
                &SeparateArt::default(),
                &mut |_| {},
            )
            .unwrap();
        let replaced = relay.scene(&world, theirs).unwrap().unwrap();
        let cleanup_theirs = answer(
            relay
                .agent
                .delete(relay.url("/scene"))
                .header("x-api-key", &connection.key)
                .query("clientId", &world.id)
                .query("sceneId", theirs)
                .call(),
        );
        let cleanup = answer(
            relay
                .agent
                .delete(relay.url("/scene"))
                .header("x-api-key", &connection.key)
                .query("clientId", &world.id)
                .query("sceneId", &id)
                .call(),
        );
        for folder in [&child, &parent] {
            answer(
                relay
                    .agent
                    .delete(relay.url("/delete-folder"))
                    .header("x-api-key", &connection.key)
                    .query("clientId", &world.id)
                    .query("folderId", &folder.id)
                    .call(),
            )
            .unwrap();
        }
        assert!(folders.contains(&child), "{folders:?}");
        assert_eq!(child.label(), "MapSloth link test / Nested");
        assert_eq!(updated["folder"], child.id.as_str(), "moved into it");
        assert_eq!(third["folder"], child.id.as_str(), "stays in it");
        assert_eq!(third["navName"], "Named in Foundry", "kept");
        assert_eq!(third["navigation"], false, "the send's option");
        assert_eq!(
            (
                third["initial"]["x"].as_f64(),
                third["initial"]["y"].as_f64(),
                third["initial"]["scale"].as_f64()
            ),
            (Some(200.0), Some(300.0), Some(0.5)),
            "start view: cells × 100 px, 50 px per cell on screen = 0.5"
        );
        let thumb = third["thumb"].as_str().unwrap();
        assert!(
            thumb.contains("/MapSloth-link-test-thumb.webp?v="),
            "{thumb}"
        );
        assert!(
            listed
                .iter()
                .any(|s| s.id == id && s.folder.as_deref() == Some(child.id.as_str())),
            "{listed:?}"
        );
        cleanup_theirs.unwrap();
        assert_eq!(state, SceneState::Other);
        assert!(!adopted.created);
        assert_eq!(replaced["_id"], theirs, "kept its id");
        assert_eq!(
            ids(&replaced, "walls"),
            vec![kept_wall.clone()],
            "the hand-made wall replaced by ours"
        );
        assert_eq!(replaced["levels"].as_array().unwrap().len(), 1);
        let src = replaced["levels"][0]["background"]["src"].as_str().unwrap();
        assert!(src.contains(".jpg?v="), "opaque, smaller: JPEG ({src})");
        assert!(!second.created);
        assert_eq!(
            (first.images, second.images, second.unchanged),
            (1, 0, 1),
            "the level image didn't change: not uploaded again"
        );
        let src = updated["levels"][0]["background"]["src"].as_str().unwrap();
        assert!(
            src.starts_with(&format!(
                "worlds/{}/scenes/MapSloth-link-test/MapSloth-link-test.webp?v=",
                world.world
            )),
            "{src}"
        );
        assert_eq!(
            second.removed, 4,
            "the gone wall (three pieces around the door) and the moved light"
        );
        let walls = ids(&updated, "walls");
        assert_eq!(walls.len(), 2, "our wall and the one drawn in Foundry");
        assert!(walls.contains(&kept_wall), "an unchanged wall keeps its id");
        assert_eq!(updated["lights"].as_array().unwrap().len(), 1);
        assert_eq!(updated["lights"][0]["x"], 200.0);
        cleanup.unwrap();
    }
}
