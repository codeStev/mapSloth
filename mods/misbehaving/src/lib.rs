//! For MapSloth's tests: a mod that hangs, crashes, fails halfway and
//! takes too much memory.

wit_bindgen::generate!({
    path: "../../crates/mapsloth-mods/wit",
    inline: "
        package example:misbehaving;
        world misbehaving {
            import mapsloth:mods/log@1.0.0;
            import mapsloth:mods/map-edit@1.0.0;
            import mapsloth:mods/canvas@1.0.0;
            export mapsloth:mods/commands@1.0.0;
            export mapsloth:mods/tools@1.0.0;
            export mapsloth:mods/exporters@1.0.0;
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
    types::{Color, NewLight, Point},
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
                    && map_edit::resize(Point { x: -1.0, y: 1e9 }).is_err();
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
