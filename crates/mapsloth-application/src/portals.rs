//! Use case: portals (Portal tool, portal panel): areas leading to another
//! area on the same map, or to an anchor in another map.

use mapsloth_domain::{
    command::{AddPortalCommand, CommandError, RemovePortalCommand, SetPortalCommand},
    geometry::{Point, Rect},
    id::{AnchorId, LevelId, PortalId},
    level::on_level,
    opaque::Opaque,
    portal::{Anchor, Portal, Target, Trigger},
    scene::Scene,
};

use crate::{editor::SceneEditor, ports::IdGenerator};

/// Adds a portal at `area`, leading to `to` on the same map if given
/// (unlinked otherwise). One undo step.
pub fn add_portal(
    editor: &mut SceneEditor,
    ids: &mut dyn IdGenerator,
    area: Rect,
    from: LevelId,
    to: Option<Rect>,
) -> Result<PortalId, CommandError> {
    let id = PortalId(ids.next_id());
    let number = editor.scene().portals.len() + 1;
    let here = editor.scene().level.id;
    let mut anchor = |rect, level| Anchor {
        id: AnchorId(ids.next_id()),
        rect,
        facing: 0.0,
        level,
        art: None,
    };
    let start = anchor(area, None);
    // A target drawn on another level leads there (stairs).
    let target_level = (here != from).then_some(here);
    let portal = Portal {
        id,
        label: format!("Portal {number}"),
        anchor: start,
        target: to.map_or(Target::None, |rect| {
            Target::Here(anchor(rect, target_level))
        }),
        bidirectional: true,
        trigger: Trigger::Enter,
        elevation_change: 0.0,
        active: true,
        levels: vec![from],
        opaque: Opaque::default(),
    };
    editor.execute(&AddPortalCommand { portal, at: None })?;
    Ok(id)
}

/// Where `portal` leads, in words, as seen on the current level.
pub fn leads_to(scene: &Scene, portal: &Portal) -> String {
    let named = |level: LevelId| {
        scene
            .levels()
            .into_iter()
            .find(|i| i.id == level)
            .map_or_else(|| "another level".to_string(), |i| format!("“{}”", i.name))
    };
    match &portal.target {
        Target::None => "Not linked yet".into(),
        Target::Here(Anchor { level: Some(l), .. }) => match portal.levels.first() {
            _ if *l != scene.level.id => format!("Leads to the target area on {}", named(*l)),
            Some(from) if from != l => format!("Leads here from {}", named(*from)),
            _ => "Leads to the other area on this map".into(),
        },
        Target::Here(_) => "Leads to the other area on this map".into(),
        Target::Elsewhere { label, file, .. } => match file {
            Some(f) => format!("Leads to “{label}” in {f}"),
            None => format!("Leads to “{label}” in another map"),
        },
    }
}

/// The topmost portal whose start or same-map target area contains `p`.
pub fn portal_at(scene: &Scene, p: Point) -> Option<PortalId> {
    scene
        .level_portals()
        .rev()
        .find(|portal| {
            let level = scene.level.id;
            let start_here = on_level(&portal.levels, level);
            (start_here && portal.anchor.rect.contains(p))
                || matches!(&portal.target, Target::Here(a)
                    if a.rect.contains(p) && a.level.map_or(start_here, |l| l == level))
        })
        .map(|portal| portal.id)
}

/// Changes portal `id` with `change` (one undo step).
pub fn edit_portal(
    editor: &mut SceneEditor,
    id: PortalId,
    change: impl FnOnce(&mut Portal),
) -> Result<(), CommandError> {
    let mut portal = editor
        .scene()
        .portal(id)
        .cloned()
        .ok_or(CommandError::UnknownPortal(id))?;
    change(&mut portal);
    editor.execute(&SetPortalCommand { portal })
}

/// Removes portal `id` (one undo step).
pub fn remove_portal(editor: &mut SceneEditor, id: PortalId) -> Result<(), CommandError> {
    editor.execute(&RemovePortalCommand { id })
}

/// The areas of `scene` other maps can link to: each portal's start,
/// labelled with the portal's label.
pub fn anchors(scene: &Scene) -> Vec<(AnchorId, String)> {
    scene
        .portals
        .iter()
        .map(|p| (p.anchor.id, p.label.clone()))
        .collect()
}

/// Links portal `id` to `anchor` in map `other` (found at `file`, relative
/// to this map's file, if known). One undo step.
pub fn link_elsewhere(
    editor: &mut SceneEditor,
    id: PortalId,
    other: &Scene,
    anchor: AnchorId,
    file: Option<String>,
) -> Result<(), CommandError> {
    let label = other
        .portal_with_anchor(anchor)
        .map(|p| format!("{} – {}", other.name, p.label))
        .unwrap_or_else(|| other.name.clone());
    edit_portal(editor, id, |p| {
        p.target = Target::Elsewhere {
            scene: other.id,
            anchor,
            file,
            label,
        };
    })
}

/// The area `anchor` stands for in `scene`.
pub fn anchor_rect(scene: &Scene, anchor: AnchorId) -> Option<Rect> {
    let portal = scene.portal_with_anchor(anchor)?;
    if portal.anchor.id == anchor {
        return Some(portal.anchor.rect);
    }
    match &portal.target {
        Target::Here(a) if a.id == anchor => Some(a.rect),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::{Document, new_scene},
        levels,
        ports::SequentialIdGenerator,
    };

    fn rect(x: f64, y: f64) -> Rect {
        Rect::spanning(Point::new(x, y), Point::new(x + 1.0, y + 2.0))
    }

    #[test]
    fn same_map_portals_are_found_at_both_ends() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let ground = doc.scene().level.id;
        let id = add_portal(
            doc.editor_mut(),
            &mut ids,
            rect(2.0, 2.0),
            ground,
            Some(rect(10.0, 2.0)),
        )
        .unwrap();
        assert_eq!(portal_at(doc.scene(), Point::new(2.5, 3.0)), Some(id));
        assert_eq!(
            portal_at(doc.scene(), Point::new(10.5, 3.0)),
            Some(id),
            "the target end too"
        );
        assert_eq!(portal_at(doc.scene(), Point::new(6.0, 3.0)), None);
        assert_eq!(doc.scene().portal(id).unwrap().label, "Portal 1");
        edit_portal(doc.editor_mut(), id, |p| p.trigger = Trigger::Gm).unwrap();
        remove_portal(doc.editor_mut(), id).unwrap();
        assert!(doc.scene().portals.is_empty());
    }

    #[test]
    fn stairs_lead_to_a_target_on_another_level() {
        let mut ids = SequentialIdGenerator::default();
        let mut doc = Document::new(new_scene(&mut ids));
        let ground = doc.scene().level.id;
        let upper = levels::add_level(doc.editor_mut(), &mut ids, "Upper").unwrap();
        // Entrance drawn below, target drawn after switching up.
        let id = add_portal(
            doc.editor_mut(),
            &mut ids,
            rect(2.0, 2.0),
            ground,
            Some(rect(2.0, 2.0)),
        )
        .unwrap();
        let portal = doc.scene().portal(id).unwrap();
        assert_eq!(portal.levels, [ground]);
        assert_eq!(portal.target_level(), Some(upper));
        assert_eq!(
            portal_at(doc.scene(), Point::new(2.5, 3.0)),
            Some(id),
            "the target end shows upstairs"
        );
        let said = |doc: &Document| leads_to(doc.scene(), doc.scene().portal(id).unwrap());
        assert_eq!(said(&doc), "Leads here from “Ground floor”");
        levels::switch_level(doc.editor_mut(), ground).unwrap();
        assert_eq!(portal_at(doc.scene(), Point::new(2.5, 3.0)), Some(id));
        assert!(said(&doc).starts_with("Leads to the target area on “"));
    }

    #[test]
    fn portals_link_to_anchors_in_other_maps() {
        let mut ids = SequentialIdGenerator::default();
        let mut cellar = Document::new(new_scene(&mut ids));
        let door = add_portal(
            cellar.editor_mut(),
            &mut ids,
            rect(1.0, 1.0),
            LevelId(0),
            None,
        )
        .unwrap();
        edit_portal(cellar.editor_mut(), door, |p| p.label = "Trapdoor".into()).unwrap();
        let (anchor, label) = anchors(cellar.scene())[0].clone();
        assert_eq!(label, "Trapdoor");
        assert_eq!(anchor_rect(cellar.scene(), anchor), Some(rect(1.0, 1.0)));

        let mut house = Document::new(new_scene(&mut ids));
        let stairs = add_portal(
            house.editor_mut(),
            &mut ids,
            rect(5.0, 5.0),
            LevelId(0),
            None,
        )
        .unwrap();
        link_elsewhere(
            house.editor_mut(),
            stairs,
            cellar.scene(),
            anchor,
            Some("cellar.slothmap".into()),
        )
        .unwrap();
        match &house.scene().portal(stairs).unwrap().target {
            Target::Elsewhere {
                scene,
                anchor: a,
                file,
                label,
            } => {
                assert_eq!((*scene, *a), (cellar.scene().id, anchor));
                assert_eq!(file.as_deref(), Some("cellar.slothmap"));
                assert!(label.ends_with("Trapdoor"), "{label}");
            }
            other => panic!("{other:?}"),
        }
        house.editor_mut().undo().unwrap();
        assert_eq!(house.scene().portal(stairs).unwrap().target, Target::None);
    }
}
