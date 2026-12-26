//! Sending a scene straight into a running Foundry world through the
//! Foundry REST API relay (ADR-0073).

mod documents;
mod relay;
#[cfg(test)]
mod tests;

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use image::{RgbaImage, imageops};
use mapsloth_application::{
    bake::{LevelBake, SeparateArt},
    ports::DecodedImage,
    progress::{Cancelled, Steps},
};
use mapsloth_domain::{door::DoorSound, scene::Scene};
use mapsloth_image_encoding::fitting;
use mapsloth_plugin_api::{
    BAKED, Connection, Destination, DoorSoundFiles, Exporter, ImageFormat, LinkError, SceneOptions,
    SceneState, Sent, VttFolder, VttLink, VttScene, VttStructure, World,
};
use serde_json::{Value, json};

pub(crate) use self::documents::{fnv, marked, rename_source};
use self::{
    documents::{keep_theirs, retarget, sent_by_mapsloth, sources, stale, without_unchanged_tiles},
    relay::{Encoded, Relay},
};
use crate::{
    FoundryExporter, image_src, package,
    scene::{doc_id, initial_level},
};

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
        &FoundryExporter {
            images: ImageFormat::Png,
        }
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
        progress: &mut Steps<'_>,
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
            ImageFormat::default(),
        );
        progress("Checking the scene in Foundry…", None)?;
        let existing = relay.scene(world, to.scene)?;
        let images = Images {
            relay: &relay,
            world,
            // Images live in the world they are sent to (ADR-0079), so
            // they leave with it.
            home: format!("worlds/{}/scenes/{folder}", folder_name(&world.world)),
            known: existing.as_ref().map(sources).unwrap_or_default(),
        };
        let mut document = package.document;
        let total = package.images.len();
        let mut unchanged = 0;
        for (i, (file, image)) in package.images.iter().enumerate() {
            let encoded = encode(image, to.smaller_images)?;
            let name = file.with_extension(encoded.extension);
            let (src, uploaded) = images.put(&file_name(&name), &encoded, &mut || {
                let step = format!("Uploading image {} of {total}…", i + 1);
                progress(&step, Some(uploaded_share(i, total)))
            })?;
            rename_source(&mut document, &image_src(&name.with_extension("png")), &src);
            unchanged += usize::from(!uploaded);
        }
        // The scene list's preview: the level it opens on, small (ADR-0080).
        if let Some(level) = initial_level(levels) {
            let encoded = encode(&thumbnail(&level.baked.image), false)?;
            let name = format!("{folder}-thumb.{}", encoded.extension);
            let (src, _) = images.put(&name, &encoded, &mut || {
                progress(
                    "Uploading the thumbnail…",
                    Some(uploaded_share(total, total)),
                )
            })?;
            document["thumb"] = json!(src);
        }
        // From here on the scene is changed: a stop would leave it half done.
        progress("Sending the scene…", Some(SCENE))?;
        shown_as(&mut document, &to.options, levels);
        let document = retarget(marked(document), &doc_id(scene.id.0), to.scene);
        let removed = write_scene(&relay, to, existing.as_ref(), document, progress)?;
        Ok(Sent {
            created: existing.is_none(),
            images: total - unchanged,
            unchanged,
            removed,
        })
    }
}

/// How much of a send is done once the images are there; baking them is
/// the first part.
const SCENE: f32 = 0.9;

/// How much of a send is done before image `i` of `count` is uploaded.
fn uploaded_share(i: usize, count: usize) -> f32 {
    BAKED + (SCENE - BAKED) * i as f32 / count.max(1) as f32
}

/// The images of a scene in the user data. Their file names stay; the
/// scene names them with their content hash (`?v=`), so a changed one shows
/// at once and one the scene names already isn't uploaded again (ADR-0079).
struct Images<'a> {
    relay: &'a Relay<'a>,
    world: &'a World,
    /// Their folder: `worlds/<world>/scenes/<scene>`.
    home: String,
    /// What the scene in Foundry names already.
    known: HashSet<String>,
}

impl Images<'_> {
    /// Puts `encoded` there as `name` unless it is there already: the
    /// source naming it, and whether it was uploaded (`uploading` is called
    /// before).
    fn put(
        &self,
        name: &str,
        encoded: &Encoded,
        uploading: &mut dyn FnMut() -> Result<(), Cancelled>,
    ) -> Result<(String, bool), LinkError> {
        let src = format!("{}/{name}?v={:016x}", self.home, fnv(&encoded.bytes));
        if self.known.contains(&src) {
            return Ok((src, false));
        }
        uploading()?;
        self.relay.upload(self.world, &self.home, name, encoded)?;
        Ok((src, true))
    }
}

pub(crate) fn file_name(file: &Path) -> String {
    file.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Sets how the VTT shows the scene (ADR-0080).
fn shown_as(document: &mut Value, options: &SceneOptions, levels: &[LevelBake]) {
    document["navigation"] = json!(options.navigation);
    if let (Some((center, zoom)), Some(level)) = (options.start_view, levels.first()) {
        let ppc = f64::from(level.baked.pixels_per_cell);
        document["initial"] = json!({
            "x": (center.x * ppc).round(),
            "y": (center.y * ppc).round(),
            "scale": (zoom / ppc * 1000.0).round() / 1000.0,
        });
    }
}

/// Creates the scene `document` or updates `existing` with it; returns how
/// many documents of an earlier send were removed.
fn write_scene(
    relay: &Relay<'_>,
    to: &Destination<'_>,
    existing: Option<&Value>,
    document: Value,
    progress: &mut Steps<'_>,
) -> Result<usize, LinkError> {
    // Too late to stop.
    let mut tell = |step: &str| {
        let _ = progress(step, Some(SCENE));
    };
    let world = to.world;
    let scene = format!("Scene.{}", to.scene);
    // `override` resets what the data leaves out (folder, permissions,
    // navigation, other modules' flags): the scene's own are kept.
    let document = match existing {
        Some(old) => keep_theirs(old, document),
        None => document,
    };
    let folder = to
        .folder
        .or_else(|| existing.and_then(|old| old["folder"].as_str()));
    // A scene MapSloth didn't send gets all its walls, lights, regions
    // and levels replaced (it has no marks telling ours apart).
    let (before, after) = existing
        .map(|old| stale(old, &document, !sent_by_mapsloth(old)))
        .unwrap_or_default();
    for (i, uuid) in before.iter().enumerate() {
        tell(&format!(
            "Removing changed walls, lights and regions ({} of {})…",
            i + 1,
            before.len()
        ));
        relay.delete(world, &format!("{scene}.{uuid}"))?;
    }
    tell("Sending the scene…");
    relay.post(
        "/create",
        world,
        &json!({
            "entityType": "Scene",
            "keepId": true,
            "override": existing.is_some(),
            "data": match existing {
                Some(old) => without_unchanged_tiles(old, document),
                None => document,
            },
        }),
    )?;
    // `create` takes no folder (and `override` drops it): set apart.
    if let Some(place) = folder {
        tell("Putting the scene into its folder…");
        relay.update(world, &scene, &json!({ "folder": place }))?;
    }
    // Levels go last: a scene can't lose its last one.
    for uuid in &after {
        relay.delete(world, &format!("{scene}.{uuid}"))?;
    }
    if to.options.activate {
        tell("Activating the scene for the players…");
        relay.update(world, &scene, &json!({ "active": true }))?;
    }
    Ok(before.len() + after.len())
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
pub(crate) fn folder_name(name: &str) -> String {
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

/// `image` as lossless WebP, or as JPEG if `smaller` and it is opaque
/// (ADR-0079).
fn encode(image: &DecodedImage, smaller: bool) -> Result<Encoded, LinkError> {
    let wanted = if smaller {
        ImageFormat::Jpeg
    } else {
        ImageFormat::WebP
    };
    let format = fitting(image, wanted);
    let bytes = mapsloth_image_encoding::encode(image, format)
        .map_err(|e| LinkError::Encode(e.to_string()))?;
    Ok(Encoded {
        bytes,
        extension: format.extension(),
        mime: if format == ImageFormat::Jpeg {
            "image/jpeg"
        } else {
            "image/webp"
        },
    })
}

/// The scene list's preview of `image`: 400 pixels wide at most.
pub(crate) fn thumbnail(image: &DecodedImage) -> DecodedImage {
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
