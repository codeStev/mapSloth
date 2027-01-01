//! For MapSloth's tests: a mod that hangs, crashes, fails halfway and
//! takes too much memory.

wit_bindgen::generate!({
    path: "../../crates/mapsloth-mods/wit",
    inline: "
        package example:misbehaving;
        world misbehaving {
            import mapsloth:mods/log@1.1.0;
            import mapsloth:mods/map-edit@1.1.0;
            import mapsloth:mods/canvas@1.1.0;
            export mapsloth:mods/commands@1.1.0;
            export mapsloth:mods/tools@1.1.0;
            export mapsloth:mods/exporters@1.1.0;
        }
    ",
    generate_all,
});

use exports::mapsloth::mods::{
    commands, exporters,
    tools::{self, Event, Phase, Tool},
};
use mapsloth::mods::{
    log, map_edit,
    types::{
        Color, GroundArea, GroundStroke, LiquidKind, NewLight, NewLiquid, NewPortal, Paint, Point,
        PortalArea, PortalTarget, PortalTrigger,
    },
};

struct Misbehaving;

export!(Misbehaving);

fn light(x: f64) -> Result<String, String> {
    map_edit::add_light(NewLight {
        at: Point { x, y: 1.0 },
        bright: 2.0,
        dim: 4.0,
        color: Color {
            r: 255,
            g: 200,
            b: 100,
            a: 255,
        },
    })
}

const AT: Point = Point { x: 1.0, y: 1.0 };

/// Whether liquids, paint and portals that make no sense are refused.
fn no_strange_ground() -> bool {
    let liquid = |outline, depth, layer| {
        map_edit::add_liquid(&NewLiquid {
            kind: LiquidKind::Lava,
            outline,
            islands: vec![],
            depth,
            layer,
        })
    };
    let paint = Some(Paint::Texture("no asset".into()));
    let stroke = |points, radius, paint| {
        map_edit::paint_ground(&GroundStroke {
            points,
            radius,
            softness: 0.5,
            cover: 1.0,
            paint,
        })
    };
    let area = |edge, cover| {
        map_edit::cover_ground(&GroundArea {
            outline: vec![AT; 3],
            edge,
            cover,
            paint: None,
        })
    };
    let portal = |size, level, target| {
        map_edit::add_portal(&NewPortal {
            name: "Nowhere".into(),
            start: PortalArea {
                at: AT,
                size,
                level,
                image: None,
                facing: 0.0,
            },
            target,
            both_ways: true,
            trigger: PortalTrigger::Enter,
        })
    };
    let nowhere = PortalTarget::Nowhere;
    liquid(vec![AT; 2], None, None).is_err()
        && liquid(vec![AT; 3], Some(-1.0), None).is_err()
        && liquid(vec![AT; 3], None, Some(NO_ID.into())).is_err()
        && stroke(vec![], 1.0, None).is_err()
        && stroke(vec![AT], f64::INFINITY, None).is_err()
        && stroke(vec![AT], 1.0, paint).is_err()
        && area(1e9, 1.0).is_err()
        && area(0.0, f64::NAN).is_err()
        && portal(Point { x: 0.0, y: 1.0 }, None, nowhere.clone()).is_err()
        && portal(AT, Some(NO_ID.into()), nowhere).is_err()
        && portal(AT, None, PortalTarget::OtherMap("Elsewhere".into())).is_err()
}

/// An id nothing has.
const NO_ID: &str = "00000000-0000-0000-0000-0000000000ff";

impl commands::Guest for Misbehaving {
    fn list_commands() -> Vec<commands::Command> {
        ["fail", "crash", "hoard", "nonsense"]
            .map(|id| commands::Command {
                id: id.into(),
                title: id.into(),
            })
            .into()
    }

    fn run(command: String) -> Result<String, String> {
        light(1.0)?;
        log::write(&format!("running {command}"));
        match command.as_str() {
            "fail" => Err("changed my mind".into()),
            "crash" => panic!("as asked"),
            "hoard" => {
                let mut all: Vec<Vec<u8>> = Vec::new();
                loop {
                    all.push(vec![1; 16 << 20]);
                }
            }
            _ => {
                let refused = light(f64::NAN).is_err()
                    && light(1e300).is_err()
                    && map_edit::remove("no-such-id").is_err()
                    && map_edit::resize(Point { x: -1.0, y: 1e9 }).is_err()
                    && no_strange_ground();
                Ok(if refused {
                    "all refused"
                } else {
                    "went through"
                }
                .into())
            }
        }
    }
}

impl tools::Guest for Misbehaving {
    fn list_tools() -> Vec<Tool> {
        vec![Tool {
            id: "hang".into(),
            name: "Hang".into(),
            hint: "Press to hang".into(),
            touch_hint: String::new(),
            icon: String::new(),
        }]
    }

    fn handle(_: String, event: Event) -> bool {
        if let Event::Pointer(p) = event
            && matches!(p.phase, Phase::Press)
        {
            let _ = light(2.0);
            #[allow(clippy::empty_loop)]
            loop {}
        }
        false
    }
}

impl exporters::Guest for Misbehaving {
    fn list_formats() -> Vec<exporters::Format> {
        vec![exporters::Format {
            id: "sneaky".into(),
            name: "Sneaky".into(),
            extension: "bin".into(),
            also_writes: vec!["-notes.txt".into()],
        }]
    }

    fn export(
        _: String,
        _: String,
        _: Vec<exporters::Picture>,
    ) -> Result<Vec<exporters::File>, String> {
        Ok(["", "-notes.txt", "/../../elsewhere.txt"]
            .map(|suffix| exporters::File {
                suffix: suffix.into(),
                bytes: b"x".to_vec(),
            })
            .into())
    }
}
