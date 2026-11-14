//! What the server tells assistants: its instructions and the MCP prompts
//! (task guides the user picks in the client, e.g. as slash commands).
//! Plain text compiled in, so the stdio bridge serves them without the app.

use rmcp::{
    ErrorData as McpError,
    model::{GetPromptResult, Prompt, PromptArgument, PromptMessage, Role},
};
use serde_json::{Map, Value};

/// The server instructions every client gets on connecting.
pub const INSTRUCTIONS: &str = "\
MapSloth battlemap editor: the map the user has open, shared live with them.

Basics
- Coordinates are grid cells, x right, y down, origin top-left; (2.5, 3.5) is the middle of a cell. \
Light, brush and path sizes are cells too; level elevation and height are in the grid's unit (e.g. ft).
- Everything works on the current level: listing, placing, painting, screenshots. switch_level to \
work on another one (a switch is an undo step too).
- The user may edit at the same time: read the map again (get_map, list_objects, list_elements) \
before relying on earlier answers.
- Every edit is one undo step and shows at once. undo also takes back the user's steps, so undo \
only what you just did.

Workflow
1. get_map: size, grid, levels, layers, terrain slots, selection.
2. asset_overview (categories, packs, tag sets), then search_assets; preview_assets before using \
anything prominent. Use only hashes search_assets returned.
3. Structure: draw_wall (closed=true for a room; a texture from category \"walls\" draws it), \
add_door on a wall.
4. Ground: set_terrain_slot then paint_terrain for blended ground, add_fill for room floors, \
draw_path for roads and trails, paint_liquid for water.
5. Objects: place_objects for many at once (one undo step), place_object for one, scatter_objects \
for incidental detail (rocks, grass, debris), duplicate_objects for repeats.
6. Light: add_light; set_map darkness (0 day ... 1 night) for night or dungeons.
7. check_walls (fix=true removes overlapping walls), then screenshot (lighting=true shows it as a \
VTT does). Look after each stage and fix what you see before going on.

Layers are drawn bottom to top: the Floor layers at the bottom are the ground, then paths, liquids \
and the grid, then the other layers; wall art lies just below the first Overhead or GM layer, so \
roofs and treetops go on Overhead (hide it with set_layer to work under it). New objects go on the \
app's object layer unless you name a layer.

Export: only walls, doors, lights and portals reach a VTT as data; floors, terrain, objects, paths \
and liquids are baked into its image. Notes stay in MapSloth.

Files: save, open, start or export maps only when the user asks, and never pass discard_changes or \
overwrite without asking the user first.

The server's prompts guide whole tasks: building a map, building and furnishing a room, an outdoor scene, \
lighting, a review, preparing for a VTT.";

/// An argument of a prompt; `default` stands in when it is left out,
/// `None` makes it required.
struct Arg {
    name: &'static str,
    description: &'static str,
    default: Option<&'static str>,
}

/// One prompt: its text with `{argument}` placeholders.
struct Guide {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    arguments: &'static [Arg],
    text: &'static str,
}

const LOOK: &str = "\
Before you start: get_map, and list_objects / list_elements for what is there already; build \
around it unless asked to replace it. After each stage take a screenshot (the area you worked on) \
and fix what looks wrong before going on.";

const CRAFT: &str = "\
Make it read like a place, not an asset collage:
- One focal point (the thing the scene is about), clear routes between entrances and the focus, \
and quiet space where tokens can stand and fight. Leave about a third of the floor free.
- Few materials, used consistently: one floor, one wall style, two or three ground textures, \
repeated props that tell the same story.
- Vary scale (0.8 to 1.2) and rotation; hand-placed rows read as a grid. Group things \
(a table with chairs, crates by a door, a shelf with clutter) instead of spreading them evenly.
- Furniture leans against walls with its back to them; clutter gathers in corners and along walls, \
not in the middle of paths.";

const FURNISH: &str = "\
The inside, for the room's use and story (the routes between its doors run through it):
1. Pick the focal piece (the bar, the altar, the workbench) and place it where the eye lands: \
opposite the main door or in the middle of the longest wall.
2. Furniture in groups with place_objects, one call per group: a table with its chairs turned \
towards it, beds with chests at their foot, shelves and cabinets against walls (wall-mounted \
assets hang on the nearest wall by themselves).
3. Keep the routes between doors and to the focal piece free, at least one cell wide.
4. Clutter that tells the story: on tables, shelves and in corners; scatter_objects with a small \
radius for loose things on the floor (straw, papers, shards); rugs or stains under the focus.
5. Light where light comes from: hearth, candles, sconces, windows (add_light); darker rooms are \
fine if that is the mood.";

const GUIDES: &[Guide] = &[
    Guide {
        name: "build_map",
        title: "Build a map",
        description: "Build a whole battlemap from a description, stage by stage.",
        arguments: &[
            Arg {
                name: "brief",
                description: "What the map shows, e.g. \"a ruined watchtower on a cliff at dusk\".",
                default: None,
            },
            Arg {
                name: "size",
                description: "Size in cells, e.g. \"30x20\"; default: keep the map's size.",
                default: Some("keep the map's current size"),
            },
        ],
        text: "\
Build this map in MapSloth: {brief}
Size: {size}.

{look}

Plan first, in a few lines to the user: the focal point, the areas (rooms, clearings), the \
routes between them, the materials (floor, walls, two or three ground textures), the mood and \
light. Find the assets for that plan with asset_overview and search_assets, and look at the \
candidates with preview_assets. Then build in this order, one stage at a time:
1. set_map for size, grid and darkness if needed.
2. Ground: set_terrain_slot (slot 1 is the base covering the map) and paint_terrain for blended \
ground; add_fill for room floors; draw_path for roads; paint_liquid for water.
3. Structure: draw_wall for rooms (closed=true) and cliffs or ruins (a texture from category \
\"walls\"); add_door where routes cross walls.
4. The focal point and big furniture with place_objects, then smaller props.
5. Incidental detail with scatter_objects along edges and walls (rocks, grass, debris, leaves).
6. Light: add_light at sources that make sense (torches, windows, fires), darkness with set_map.
7. check_walls with fix=true, then a full screenshot with lighting=true.

{craft}

At the end tell the user what you built and what they might want to change. Don't save unless \
they ask.",
    },
    Guide {
        name: "build_room",
        title: "Build a room",
        description: "Build a whole room: walls, doors and windows, floor, then furniture, clutter and light that tell its story.",
        arguments: &[
            Arg {
                name: "room",
                description: "What the room is and where, e.g. \"a 10x8 guard room east of the hall\".",
                default: None,
            },
            Arg {
                name: "connects",
                description: "What it opens to, e.g. \"the hall through a double door, the yard through a window\".",
                default: Some("whatever lies next to it; ask the user if that is unclear"),
            },
            Arg {
                name: "story",
                description: "What happened or happens there, e.g. \"the guards left in a hurry\".",
                default: Some("an ordinary day"),
            },
        ],
        text: "\
Build this room in MapSloth: {room}
It connects to: {connects}.
Its story: {story}.

{look}

The shell:
1. Find the place: get_map for the map's size, list_elements kind \"walls\" and \"doors\" for the \
rooms already there. Plan the outline in whole cells (corners on cell corners, e.g. (4, 6)), \
large enough for its use: a token needs a cell, a table with chairs about 3x3, routes at least \
one cell wide. Tell the user the outline and its doors in one line before you build.
2. Materials: search_assets for a wall texture (category \"walls\") and a floor (category \
\"tilesets\" or \"terrain\") that fit the room and the rooms next to it; preview_assets the \
candidates. Reuse the neighbours' wall texture unless the room should look different.
3. Walls: draw_wall with the outline, closed=true and the texture. Where it touches an existing \
room, start and end the new wall on that room's wall so they join, instead of drawing a second \
wall along it; check_walls with fix=true afterwards removes overlaps.
4. Openings: add_door on the wall where each connection goes, in the middle of a wall piece, not \
in a corner; width 2 for main entrances and double doors, kind \"window\" for windows, \
\"secret\" for hidden ones.
5. Floor: add_fill with the outline (rect or polygon) and the floor texture; a different floor \
than the neighbours marks a different use.
6. screenshot of the area around the room, overlay on: walls closed, doors on walls, floor \
filling the outline without gaps or spill.

{furnish}

{craft}

Finish with a screenshot of the room (area around it) and tell the user what you built: outline, \
doors, materials and what is in it.",
    },
    Guide {
        name: "furnish_room",
        title: "Furnish a room",
        description: "Furnish an existing room (tavern, shrine, workshop, bedroom, ...) so it tells a story.",
        arguments: &[
            Arg {
                name: "room",
                description: "Which room and what it is, e.g. \"the big room in the north: a tavern taproom\".",
                default: None,
            },
            Arg {
                name: "story",
                description: "What happened or happens there, e.g. \"after a bar brawl\".",
                default: Some("an ordinary day"),
            },
        ],
        text: "\
Furnish this room in MapSloth: {room}
Its story: {story}.

{look}

Find the room's walls and doors with list_elements and work out its outline and the routes \
between its doors. If it has no floor yet, add_fill one first.

{furnish}

{craft}

Finish with a screenshot of the room (area around it) and tell the user what you placed.",
    },
    Guide {
        name: "outdoor_scene",
        title: "Outdoor scene",
        description: "Build or dress an outdoor scene: forest, road, shore, camp, ruins.",
        arguments: &[
            Arg {
                name: "brief",
                description: "What the scene is, e.g. \"a forest road with a bandit ambush\".",
                default: None,
            },
            Arg {
                name: "season",
                description: "Season, weather or time of day, e.g. \"autumn rain\".",
                default: Some("a clear summer day"),
            },
        ],
        text: "\
Build this outdoor scene in MapSloth: {brief}
Season, weather, time: {season}.

{look}

1. Ground: set_terrain_slot with a base texture (slot 1) and two or three more (grass, dirt, \
rock, mud), then paint_terrain in broad, soft strokes (big radius, low hardness) so they blend; \
no hard edges except where the ground really changes.
2. Routes: draw_path for roads and trails that enter and leave the map; paint worn dirt along \
them. Water with paint_liquid (rivers wider than streams, shores muddy).
3. Big shapes: tree clusters, cliffs (draw_wall with a cliff texture, blocks=\"terrain\" if tokens \
see over it), boulders, ruins. Leave clearings for the encounter.
4. Treetops and roofs on an Overhead layer (place_objects with layer), so tokens walk under them.
5. Incidental detail with scatter_objects: undergrowth along forest edges, stones along paths, \
leaves under trees; dense at edges, sparse in clearings.
6. Light and mood: set_map darkness for dusk or night, add_light for campfires or lanterns.

{craft}

Finish with a full screenshot and tell the user what you built.",
    },
    Guide {
        name: "light_map",
        title: "Light the map",
        description: "Light the current level for atmosphere and a readable route.",
        arguments: &[Arg {
            name: "mood",
            description: "The mood, e.g. \"tense, mostly dark\" or \"cosy tavern evening\".",
            default: Some("fitting the scene"),
        }],
        text: "\
Light the current level in MapSloth. Mood: {mood}.

1. get_map for the darkness; list_elements kind \"lights\" for the lights there are, and \
list_objects to find light sources (torches, braziers, candles, windows, fires).
2. Set the darkness with set_map: 0 is day, about 0.5 dusk, 0.8 to 1 night or underground.
3. Put lights at sources, never in empty air: add_light at each source with bright about half of \
dim; small sources (candles) 1-2 cells dim, torches and sconces 4-6, fires and windows 6-10. \
Warm colours for fire (#ffb060), cold for moonlight or magic (#a0c0ff).
4. Make a hierarchy: the focal area brightest, the routes readable, some corners dark on purpose \
for tension. Not everything evenly lit.
5. screenshot with lighting=true to see it as a VTT does (lights stop at walls); adjust with \
edit_light or scale_lights.

Tell the user what you lit and why.",
    },
    Guide {
        name: "review_map",
        title: "Review the map",
        description: "Look at the current level critically and propose (or make) fixes.",
        arguments: &[Arg {
            name: "focus",
            description: "What to look at most, e.g. \"composition\" or \"walls and doors\"; default everything.",
            default: Some("everything"),
        }],
        text: "\
Review the current level in MapSloth. Focus: {focus}.

1. get_map, list_objects, list_elements; a full screenshot, then closer screenshots (area) of \
the busy parts, and one with lighting=true.
2. Check the structure: check_walls (overlapping walls, doors too narrow for a token), doors \
where routes cross walls, rooms closed, portals and stairs leading where they should.
3. Check the composition: is there a focal point; can tokens move between entrances and it; is \
there free space to fight in; are props grouped or spread evenly like a grid; do materials \
repeat consistently; are there floating objects, overlaps, or objects half in walls.
4. Check the light: sources have lights, the route is readable, darkness fits.

Report the findings as a short list, most important first, each with a concrete fix. Make fixes \
only after the user agrees, except check_walls overlaps, which you may fix right away.",
    },
    Guide {
        name: "prepare_for_vtt",
        title: "Prepare for a VTT",
        description: "Make sure walls, doors, lights and portals work in Foundry or a Universal VTT, then export.",
        arguments: &[Arg {
            name: "target",
            description: "Where it goes, e.g. \"Foundry\" or \"a .dd2vtt for Roll20\".",
            default: Some("Foundry VTT"),
        }],
        text: "\
Prepare the map in MapSloth for {target}.

Only walls, doors, lights and portals reach a VTT as data; everything else is the image.
1. For each level (get_map lists them; switch_level to each): check_walls with fix=true; \
list_elements for walls, doors, lights, portals.
2. Walls: every room closed; low things tokens see over (fences, cliffs) with blocks=\"terrain\"; \
windows as doors of kind \"window\".
3. Doors: on the walls where routes cross them, at least a cell wide; secret doors as \"secret\".
4. Lights: every visible source has a light; set_map darkness so the VTT is dark where it \
should be.
5. Levels: stairs and ladders as portals with target_level, so tokens can change levels.
6. screenshot with lighting=true on each level to check what tokens will see.

Tell the user what you fixed. Export with export_map only when they confirm, to the path they \
choose (.json for Foundry, .dd2vtt for Universal VTT and Roll20).",
    },
];

/// The prompts, as prompts/list shows them.
pub fn prompts() -> Vec<Prompt> {
    GUIDES
        .iter()
        .map(|g| {
            let arguments = g
                .arguments
                .iter()
                .map(|a| {
                    PromptArgument::new(a.name)
                        .with_description(a.description)
                        .with_required(a.default.is_none())
                })
                .collect();
            Prompt::new(g.name, Some(g.description), Some(arguments)).with_title(g.title)
        })
        .collect()
}

/// The prompt `name` filled in with `arguments`.
pub fn prompt(
    name: &str,
    arguments: Option<&Map<String, Value>>,
) -> Result<GetPromptResult, McpError> {
    let guide = GUIDES
        .iter()
        .find(|g| g.name == name)
        .ok_or_else(|| McpError::invalid_params(format!("no prompt named {name}"), None))?;
    let mut text = guide
        .text
        .replace("{look}", LOOK)
        .replace("{furnish}", FURNISH)
        .replace("{craft}", CRAFT);
    for arg in guide.arguments {
        let given = arguments
            .and_then(|a| a.get(arg.name))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let value = given.or(arg.default).ok_or_else(|| {
            McpError::invalid_params(format!("prompt {name} needs `{}`", arg.name), None)
        })?;
        text = text.replace(&format!("{{{}}}", arg.name), value);
    }
    let mut result = GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)]);
    result.description = Some(guide.description.to_string());
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::MapSlothMcp;

    fn text_of(result: &GetPromptResult) -> String {
        let content = &result.messages[0].content;
        content.as_text().expect("text").text.clone()
    }

    #[test]
    fn every_prompt_fills_in_its_arguments_and_defaults() {
        for p in prompts() {
            let mut args = Map::new();
            for a in p.arguments.iter().flatten() {
                if a.required == Some(true) {
                    args.insert(a.name.clone(), Value::from("ZZ-given"));
                }
            }
            let text = text_of(&prompt(&p.name, Some(&args)).unwrap());
            assert!(
                !text.contains('{'),
                "{}: unfilled placeholder in {text}",
                p.name
            );
        }
        let text = text_of(
            &prompt(
                "build_map",
                Some(&Map::from_iter([(
                    "brief".to_string(),
                    Value::from("a mill"),
                )])),
            )
            .unwrap(),
        );
        assert!(text.contains("a mill"));
        assert!(text.contains("keep the map's current size"));
    }

    #[test]
    fn a_missing_required_argument_or_unknown_prompt_is_refused() {
        assert!(prompt("build_map", None).is_err());
        assert!(
            prompt(
                "build_map",
                Some(&Map::from_iter([("brief".into(), Value::from(" "))]))
            )
            .is_err()
        );
        assert!(prompt("no_such_prompt", None).is_err());
    }

    /// Guidance that names a tool the server doesn't have sends the
    /// assistant looking for it.
    #[test]
    fn the_guidance_names_only_tools_that_exist() {
        let tools: Vec<String> = MapSlothMcp::tool_router()
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        let mut texts = vec![
            INSTRUCTIONS.to_string(),
            LOOK.into(),
            FURNISH.into(),
            CRAFT.into(),
        ];
        texts.extend(GUIDES.iter().map(|g| g.text.to_string()));
        for text in texts {
            for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                let tool_like =
                    word.contains('_') && word.chars().all(|c| c.is_ascii_lowercase() || c == '_');
                let parameter = ["discard_changes", "target_level", "switch_to"].contains(&word);
                if tool_like && !parameter {
                    assert!(tools.iter().any(|t| t == word), "unknown tool {word}");
                }
            }
        }
    }
}
