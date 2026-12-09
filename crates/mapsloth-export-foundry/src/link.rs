//! Sending a scene straight into a running Foundry world through the
//! Foundry REST API relay (ADR-0073).

use std::{
    collections::{HashMap, HashSet},
    io::Cursor,
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use image::{ImageFormat, RgbaImage};
use mapsloth_application::{
    bake::{DoorImage, LevelBake},
    ports::DecodedImage,
};
use mapsloth_domain::scene::Scene;
use mapsloth_plugin_api::{Connection, Exporter, LinkError, Sent, VttFolder, VttLink, World};
use rustls::crypto::ring;
use serde_json::{Map, Value, json};
use ureq::{
    Agent, Body,
    http::Response,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

use crate::{DATA_FOLDER, FoundryExporter, package, scene::doc_id};

/// The flag scope marking what MapSloth wrote into a scene.
const SCOPE: &str = "mapsloth";

/// Embedded collections MapSloth writes, with their Foundry document
/// names (for UUIDs).
const COLLECTIONS: [(&str, &str); 4] = [
    ("levels", "Level"),
    ("walls", "Wall"),
    ("lights", "AmbientLight"),
    ("regions", "Region"),
];

/// Sends scenes into a Foundry v14 world through the REST API relay.
#[derive(Debug, Default, Clone, Copy)]
pub struct FoundryVttLink;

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
        let answer = Relay::new(connection).get("/clients", &[])?;
        Ok(answer["clients"]
            .as_array()
            .map(|clients| clients.iter().filter_map(world).collect())
            .unwrap_or_default())
    }

    fn has_scene(
        &self,
        connection: &Connection,
        world: &World,
        scene: &Scene,
    ) -> Result<bool, LinkError> {
        Ok(Relay::new(connection)
            .scene(world, &doc_id(scene.id.0))?
            .is_some())
    }

    fn folders(&self, connection: &Connection, world: &World) -> Result<Vec<VttFolder>, LinkError> {
        let answer = Relay::new(connection).get(
            "/structure",
            &[
                ("clientId", &world.id),
                ("types", "Scene"),
                ("recursive", "true"),
                ("recursiveDepth", "20"),
            ],
        )?;
        let mut out = Vec::new();
        scene_folders(&answer["data"]["folders"], &[], &mut out);
        out.sort();
        Ok(out)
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
        let answer = Relay::new(connection).post("/create-folder", world, &body)?;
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

    fn send(
        &self,
        connection: &Connection,
        world: &World,
        scene: &Scene,
        levels: &[LevelBake],
        doors: &[DoorImage],
        files: &str,
        place: Option<&str>,
        progress: &mut dyn FnMut(&str),
    ) -> Result<Sent, LinkError> {
        if !supported(&world.version) {
            return Err(LinkError::Remote(format!(
                "“{}” runs Foundry {}; MapSloth sends scenes to Foundry v14 and later",
                world.title, world.version
            )));
        }
        let relay = Relay::new(connection);
        let folder = folder_name(files);
        let package = package(
            scene,
            levels,
            doors,
            &PathBuf::from(&folder).join(format!("{folder}.json")),
        );
        let total = package.images.len();
        for (i, (file, image)) in package.images.iter().enumerate() {
            progress(&format!("Uploading image {} of {total}…", i + 1));
            let name = file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            relay.post(
                "/upload",
                world,
                &json!({
                    "path": format!("{DATA_FOLDER}/{folder}"),
                    "filename": name,
                    "source": "data",
                    "mimeType": "image/png",
                    "overwrite": true,
                    "fileData": format!("data:image/png;base64,{}", base64(&png(image)?)),
                }),
            )?;
        }
        let document = marked(package.document);
        let id = doc_id(scene.id.0);
        progress("Checking the scene in Foundry…");
        let existing = relay.scene(world, &id)?;
        let mut removed = 0;
        if let Some(old) = &existing {
            let (before, _) = stale(old, &document);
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
                "data": document,
            }),
        )?;
        // `create` ignores a folder for a scene that exists: moved apart.
        if let Some(place) = place {
            progress("Putting the scene into its folder…");
            relay.update(world, &format!("Scene.{id}"), &json!({ "folder": place }))?;
        }
        // Levels go last: a scene can't lose its last one.
        if let Some(old) = &existing {
            let (_, after) = stale(old, &document);
            for uuid in &after {
                relay.delete(world, &format!("Scene.{id}.{uuid}"))?;
            }
            removed += after.len();
        }
        Ok(Sent {
            created: existing.is_none(),
            images: total,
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
/// anything else becomes `-`.
fn folder_name(name: &str) -> String {
    let safe: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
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
/// (removed after). Only documents MapSloth marked count.
fn stale(old: &Value, new: &Value) -> (Vec<String>, Vec<String>) {
    let (mut before, mut after) = (Vec::new(), Vec::new());
    for (collection, kind) in COLLECTIONS {
        let sent: HashMap<&str, &str> = new[collection]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| Some((d["_id"].as_str()?, d["flags"][SCOPE]["hash"].as_str()?)))
            .collect();
        for doc in old[collection].as_array().into_iter().flatten() {
            let (Some(id), Some(hash)) =
                (doc["_id"].as_str(), doc["flags"][SCOPE]["hash"].as_str())
            else {
                continue;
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

/// `image` as PNG bytes.
fn png(image: &DecodedImage) -> Result<Vec<u8>, LinkError> {
    let rgba = RgbaImage::from_raw(image.width, image.height, image.rgba.clone())
        .ok_or_else(|| LinkError::Encode("image size doesn't match its pixels".into()))?;
    let mut bytes = Cursor::new(Vec::new());
    rgba.write_to(&mut bytes, ImageFormat::Png)
        .map_err(|e| LinkError::Encode(e.to_string()))?;
    Ok(bytes.into_inner())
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
    fn new(connection: &'a Connection) -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(RootCerts::PlatformVerifier)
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
        let (before, after) = stale(&old, &new);
        let gone_wall = format!("Wall.{}", old["walls"][1]["_id"].as_str().unwrap());
        let changed_light = format!("AmbientLight.{}", old["lights"][0]["_id"].as_str().unwrap());
        assert_eq!(before, vec![gone_wall, changed_light]);
        // The renamed level is updated in place; the gone one goes last.
        assert_eq!(after, vec!["Level.level2".to_string()]);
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
    #[test]
    #[ignore = "needs a Foundry world behind a REST API relay"]
    fn a_scene_is_sent_updated_and_keeps_what_was_added_in_foundry() {
        use mapsloth_application::bake::Baked;
        use mapsloth_domain::{
            color::Color,
            geometry::Point,
            id::{LightId, SceneId, WallId},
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
        let link = FoundryVttLink;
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
            opaque: Opaque::default(),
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
        let relay = Relay::new(&connection);
        let ids = |s: &Value, c: &str| -> Vec<String> {
            s[c].as_array()
                .unwrap()
                .iter()
                .map(|d| d["_id"].as_str().unwrap().to_string())
                .collect()
        };

        let first = link
            .send(
                &connection,
                &world,
                &scene,
                &levels,
                &[],
                "link-test",
                None,
                &mut |_| {},
            )
            .unwrap();
        assert!(first.created);
        assert!(link.has_scene(&connection, &world, &scene).unwrap());
        let sent = relay.scene(&world, &id).unwrap().unwrap();
        assert_eq!(ids(&sent, "walls").len(), 2);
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
        let folders = link.folders(&connection, &world).unwrap();

        // One wall gone, the light moved.
        scene.walls.truncate(1);
        scene.lights[0].position = Point::new(2.0, 2.0);
        let second = link
            .send(
                &connection,
                &world,
                &scene,
                &levels,
                &[],
                "link-test",
                Some(&child.id),
                &mut |_| {},
            )
            .unwrap();
        let updated = relay.scene(&world, &id).unwrap().unwrap();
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
        assert!(!second.created);
        assert_eq!(second.removed, 2, "the gone wall and the moved light");
        let walls = ids(&updated, "walls");
        assert_eq!(walls.len(), 2, "our wall and the one drawn in Foundry");
        assert!(walls.contains(&kept_wall), "an unchanged wall keeps its id");
        assert_eq!(updated["lights"].as_array().unwrap().len(), 1);
        assert_eq!(updated["lights"][0]["x"], 200.0);
        cleanup.unwrap();
    }
}
