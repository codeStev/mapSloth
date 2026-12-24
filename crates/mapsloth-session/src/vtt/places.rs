//! The send dialog's *Where* tree (ADR-0076): a world's scene folders and
//! scenes, and what sending to the picked row does.

use mapsloth_plugin_api::{VttFolder, VttScene, VttStructure};

/// A row of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Place {
    /// The top level of the scene list.
    Top,
    /// A folder: the map's scene goes into it.
    Folder(VttFolder),
    /// A scene: the map updates it.
    Scene(VttScene),
}

/// A row with its indent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) place: Place,
    pub(crate) depth: i32,
}

impl Row {
    /// The row's text.
    pub(crate) fn label(&self) -> String {
        match &self.place {
            Place::Top => "Scenes (top level)".into(),
            Place::Folder(f) => f.path.last().cloned().unwrap_or_default(),
            Place::Scene(s) => s.name.clone(),
        }
    }
}

/// The tree: the top level first, then each folder followed by what is
/// in it (subfolders, then scenes), as Foundry lists them.
pub(crate) fn rows(structure: &VttStructure) -> Vec<Row> {
    let mut out = vec![Row {
        place: Place::Top,
        depth: 0,
    }];
    add(structure, None, 1, &mut out);
    out
}

fn add(structure: &VttStructure, parent: Option<&VttFolder>, depth: i32, out: &mut Vec<Row>) {
    let inside = |f: &&VttFolder| match parent {
        None => f.path.len() == 1,
        Some(p) => f.path.len() == p.path.len() + 1 && f.path.starts_with(&p.path),
    };
    for folder in structure.folders.iter().filter(inside) {
        out.push(Row {
            place: Place::Folder(folder.clone()),
            depth,
        });
        add(structure, Some(folder), depth + 1, out);
    }
    let here = parent.map(|p| p.id.as_str());
    for scene in structure
        .scenes
        .iter()
        .filter(|s| s.folder.as_deref() == here)
    {
        out.push(Row {
            place: Place::Scene(scene.clone()),
            depth,
        });
    }
}

/// Where `place` is in `rows` (folders and scenes by id), if it still is.
pub(crate) fn position(rows: &[Row], place: &Place) -> Option<usize> {
    rows.iter().position(|r| match (&r.place, place) {
        (Place::Top, Place::Top) => true,
        (Place::Folder(a), Place::Folder(b)) => a.id == b.id,
        (Place::Scene(a), Place::Scene(b)) => a.id == b.id,
        _ => false,
    })
}

/// What sending to `place` does: the scene (id) created or updated, and
/// the folder (id) it is put into. `own` is the map's scene in the world.
pub(crate) fn aim(place: &Place, own: &str) -> (String, Option<String>) {
    match place {
        Place::Top => (own.to_string(), None),
        Place::Folder(f) => (own.to_string(), Some(f.id.clone())),
        Place::Scene(s) => (s.id.clone(), None),
    }
}

/// The row picked when the tree is shown: the map's scene if the world
/// has it, else the folder used last, else the top level.
pub(crate) fn preselect(rows: &[Row], own: &str, last_folder: &str) -> usize {
    let scene = rows
        .iter()
        .position(|r| matches!(&r.place, Place::Scene(s) if s.id == own));
    let folder = || {
        rows.iter()
            .position(|r| matches!(&r.place, Place::Folder(f) if f.id == last_folder))
    };
    scene.or_else(folder).unwrap_or(0)
}

/// The line under the tree: what *Send* will do.
pub(crate) fn plan(structure: &VttStructure, place: &Place, own: &str, name: &str) -> String {
    let existing = structure.scenes.iter().find(|s| s.id == own);
    match (place, existing) {
        (Place::Scene(s), _) if s.id == own => {
            format!(
                "Updates “{}”, this map's scene. Tokens and notes stay.",
                s.name
            )
        }
        (Place::Scene(s), _) => format!(
            "Updates “{}” with this map. Tokens and notes stay; if MapSloth didn't send it, its walls, lights and levels are replaced.",
            s.name
        ),
        (Place::Folder(f), Some(s)) => format!(
            "Updates this map's scene “{}” and moves it into {}.",
            s.name,
            f.label()
        ),
        (Place::Folder(f), None) => format!("Creates the scene “{name}” in {}.", f.label()),
        (Place::Top, Some(s)) => format!("Updates this map's scene “{}” where it is.", s.name),
        (Place::Top, None) => format!("Creates the scene “{name}” at the top level."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(path: &[&str], id: &str) -> VttFolder {
        VttFolder {
            path: path.iter().map(|p| (*p).to_string()).collect(),
            id: id.into(),
        }
    }

    fn scene(id: &str, name: &str, folder: Option<&str>) -> VttScene {
        VttScene {
            id: id.into(),
            name: name.into(),
            folder: folder.map(Into::into),
        }
    }

    fn world() -> VttStructure {
        VttStructure {
            folders: vec![
                folder(&["Campaign"], "c"),
                folder(&["Campaign", "Act 1"], "a1"),
                folder(&["Tests"], "t"),
            ],
            scenes: vec![
                scene("s1", "Alley", None),
                scene("s2", "Crypt", Some("a1")),
                scene("own", "Village", Some("c")),
            ],
        }
    }

    #[test]
    fn folders_list_their_subfolders_then_their_scenes() {
        let tree: Vec<(i32, String)> = rows(&world())
            .iter()
            .map(|r| (r.depth, r.label()))
            .collect();
        let expected = [
            (0, "Scenes (top level)"),
            (1, "Campaign"),
            (2, "Act 1"),
            (3, "Crypt"),
            (2, "Village"),
            (1, "Tests"),
            (1, "Alley"),
        ];
        assert_eq!(tree, expected.map(|(d, l)| (d, l.to_string())),);
    }

    #[test]
    fn the_maps_own_scene_is_picked_first_then_the_last_folder() {
        let all = rows(&world());
        assert_eq!(all[preselect(&all, "own", "t")].label(), "Village");
        assert_eq!(all[preselect(&all, "new", "t")].label(), "Tests");
        assert_eq!(preselect(&all, "new", "gone"), 0);
    }

    #[test]
    fn a_picked_row_is_found_again_by_id_after_listing_again() {
        let all = rows(&world());
        let renamed = Place::Folder(folder(&["Campaign", "Act One"], "a1"));
        assert_eq!(position(&all, &renamed), Some(2), "by id, not by name");
        assert_eq!(
            position(&all, &Place::Scene(scene("s2", "Crypt", None))),
            Some(3)
        );
        assert_eq!(position(&all, &Place::Folder(folder(&["Gone"], "x"))), None);
        assert_eq!(position(&all, &Place::Top), Some(0));
    }

    #[test]
    fn a_folder_takes_the_maps_scene_and_a_scene_is_updated() {
        let all = rows(&world());
        let crypt = &all[3].place;
        assert_eq!(aim(crypt, "own"), ("s2".to_string(), None));
        assert_eq!(
            aim(&all[1].place, "own"),
            ("own".to_string(), Some("c".into()))
        );
        assert_eq!(aim(&Place::Top, "own"), ("own".to_string(), None));
    }

    #[test]
    fn the_plan_says_what_a_send_does() {
        let w = world();
        let all = rows(&w);
        assert_eq!(
            plan(&w, &all[1].place, "new", "Ruins"),
            "Creates the scene “Ruins” in Campaign."
        );
        assert_eq!(
            plan(&w, &all[5].place, "own", "Village"),
            "Updates this map's scene “Village” and moves it into Tests."
        );
        assert!(
            plan(&w, &all[3].place, "own", "Village").starts_with("Updates “Crypt” with this map.")
        );
        assert_eq!(
            plan(&w, &Place::Top, "own", "Village"),
            "Updates this map's scene “Village” where it is."
        );
    }
}
