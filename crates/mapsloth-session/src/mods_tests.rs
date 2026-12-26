//! Tests of the mods: installing with what they may do, switching on and
//! off, and what running ones add.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Mutex,
};

use mapsloth_application::settings::Settings;
use mapsloth_domain::scene::ContentHash;
use mapsloth_plugin_api::{
    Capability, Handled, MapCommand, ModError, ModInfo, ModParts, ModRuntime, Panel, PointerEvent,
    Tool, ToolContext, ToolView,
};

use crate::{Answer, Event, Intent, ModRow, SELECT_TOOL, ViewSwitches, tests::Fixture};

/// Mods whose file name says what they are: `cave`, `cave-2` (a newer
/// version that wants more), `broken` (doesn't start).
#[derive(Default)]
pub(crate) struct NoteModRuntime {
    installed: Mutex<BTreeMap<String, ModInfo>>,
}

fn info(path: &Path) -> Result<ModInfo, ModError> {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let (id, version, capabilities) = match stem {
        "cave" => ("cave", "1.0", vec![Capability::EditMap]),
        "cave-2" => (
            "cave",
            "2.0",
            vec![Capability::ReadMap, Capability::EditMap],
        ),
        "broken" => ("broken", "0.1", Vec::new()),
        _ => return Err(ModError::Invalid("no mod.json".into())),
    };
    Ok(ModInfo {
        id: id.into(),
        name: format!("The {id}"),
        version: version.into(),
        author: "Ada".into(),
        description: "Digs.".into(),
        capabilities,
    })
}

impl ModRuntime for NoteModRuntime {
    fn folder(&self) -> &Path {
        Path::new("/mods")
    }

    fn installed(&self) -> Vec<ModInfo> {
        self.installed.lock().unwrap().values().cloned().collect()
    }

    fn inspect(&self, path: &Path) -> Result<ModInfo, ModError> {
        info(path)
    }

    fn install(&self, path: &Path) -> Result<ModInfo, ModError> {
        let info = info(path)?;
        let mut installed = self.installed.lock().unwrap();
        installed.insert(info.id.clone(), info.clone());
        Ok(info)
    }

    fn remove(&self, id: &str) -> Result<(), ModError> {
        self.installed.lock().unwrap().remove(id);
        Ok(())
    }

    fn start(&self, id: &str, granted: &[Capability]) -> Result<ModParts, ModError> {
        let wanted = self.installed.lock().unwrap()[id].capabilities.clone();
        if id == "broken" || !wanted.iter().all(|c| granted.contains(c)) {
            return Err(ModError::Invalid("no".into()));
        }
        Ok(ModParts {
            tools: vec![Box::new(DigTool)],
            commands: vec![
                Box::new(DigMapCommand { fails: false }),
                Box::new(DigMapCommand { fails: true }),
            ],
            ..ModParts::default()
        })
    }

    fn log(&self, id: &str) -> Vec<String> {
        vec![format!("{id} says hello")]
    }
}

struct DigTool;

impl Tool for DigTool {
    fn id(&self) -> &str {
        "mod:cave:dig"
    }
    fn name(&self) -> &str {
        "Dig"
    }
    fn hint(&self) -> &str {
        "Click to dig"
    }
    fn pointer(&mut self, _: &mut ToolContext, _: &PointerEvent) {}
    fn panel(&self, _: &ToolView) -> Panel {
        Panel::default()
    }
    fn asset_picked(&mut self, _: &mut ToolContext, _: &ContentHash) -> Handled {
        Handled::No
    }
}

struct DigMapCommand {
    fails: bool,
}

impl MapCommand for DigMapCommand {
    fn id(&self) -> &str {
        if self.fails {
            "mod:cave:fail"
        } else {
            "mod:cave:dig-all"
        }
    }
    fn title(&self) -> &str {
        if self.fails { "Fail" } else { "Dig it all" }
    }
    fn run(&mut self, _: &mut ToolContext) -> Result<String, ModError> {
        if self.fails {
            Err(ModError::Failed("too deep".into()))
        } else {
            Ok("Dug 3 caves".into())
        }
    }
}

fn row(f: &Fixture) -> ModRow {
    f.session.mods().remove(0)
}

fn commands(f: &Fixture) -> Vec<String> {
    let all = f.session.commands(&ViewSwitches::default());
    let mods = all.into_iter().filter(|c| c.id.starts_with("mod:"));
    mods.map(|c| c.label).collect()
}

fn has_tool(f: &Fixture) -> bool {
    f.session.tools().iter().any(|t| t.id == "mod:cave:dig")
}

/// Picks `file` in the question *Install mods…* asks; what comes out.
fn pick(f: &mut Fixture, file: &str) -> Vec<Event> {
    pick_all(f, &[file])
}

fn pick_all(f: &mut Fixture, files: &[&str]) -> Vec<Event> {
    let asked = f.send(Intent::InstallMod);
    assert!(matches!(&asked[..], [Event::AskMods { filter }] if filter.extensions == ["slothmod"]));
    let files = files.iter().map(PathBuf::from).collect();
    f.send(Intent::Answer(Answer::Paths(files)))
}

/// Waits until `done` holds.
fn wait(f: &mut Fixture, done: impl Fn(&Fixture) -> bool) {
    for _ in 0..500 {
        f.send(Intent::Poll);
        if done(f) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the mod isn't there");
}

fn with_cave() -> Fixture {
    let mut f = Fixture::new();
    pick(&mut f, "/cave.slothmod");
    f.send(Intent::Answer(Answer::InstallMod(true)));
    wait(&mut f, has_tool);
    f
}

#[test]
fn a_mod_is_installed_once_the_user_allows_what_it_wants() {
    let mut f = Fixture::new();
    let asked = pick(&mut f, "/cave.slothmod");
    let [
        Event::AskInstallMod {
            name,
            by,
            may,
            replaces,
            ..
        },
    ] = &asked[..]
    else {
        panic!("{asked:?}");
    };
    assert_eq!((name.as_str(), by.as_str()), ("The cave", "1.0 by Ada"));
    assert_eq!(may, &["Change the open map (you can undo it)"]);
    assert_eq!(*replaces, None);
    f.send(Intent::Answer(Answer::InstallMod(false)));
    assert!(f.session.mods().is_empty(), "not without a yes");

    pick(&mut f, "/cave.slothmod");
    f.send(Intent::Answer(Answer::InstallMod(true)));
    wait(&mut f, has_tool);
    let row = row(&f);
    assert!(row.on && row.problem.is_empty());
    assert_eq!(row.log, "cave says hello");
    assert_eq!(commands(&f), ["Dig it all", "Fail"]);
}

#[test]
fn several_mods_are_asked_about_one_after_the_other() {
    let mut f = Fixture::new();
    assert!(pick_all(&mut f, &[]).is_empty(), "cancelled");
    let files = ["/holiday.slothmod", "/cave.slothmod", "/broken.slothmod"];
    let told = pick_all(&mut f, &files);
    let [
        Event::Error { title, .. },
        Event::AskInstallMod { name, .. },
    ] = &told[..]
    else {
        panic!("{told:?}");
    };
    assert_eq!(title, "Could not install holiday.slothmod");
    assert_eq!(name, "The cave");
    let next = f.send(Intent::Answer(Answer::InstallMod(false)));
    assert!(
        matches!(&next[..], [Event::AskInstallMod { name, .. }] if name == "The broken"),
        "a no is only about that one: {next:?}"
    );
    assert!(f.send(Intent::Answer(Answer::InstallMod(true))).is_empty());
    wait(&mut f, |f| !f.session.mods().is_empty());
    assert_eq!(row(&f).id, "broken");
}

#[test]
fn a_newer_version_asks_again_and_takes_the_older_one_s_place() {
    let mut f = with_cave();
    let asked = pick(&mut f, "/cave-2.slothmod");
    let [Event::AskInstallMod { may, replaces, .. }] = &asked[..] else {
        panic!("{asked:?}");
    };
    assert_eq!(may.len(), 2);
    assert_eq!(replaces.as_deref(), Some("1.0 by Ada"));
    f.send(Intent::Answer(Answer::InstallMod(true)));
    wait(&mut f, |f| row(f).by.starts_with("2.0") && has_tool(f));
    assert_eq!(f.session.mods().len(), 1);
    let tools = f.session.tools();
    let count = tools.iter().filter(|t| t.id == "mod:cave:dig").count();
    assert_eq!(count, 1, "the old version's tool is gone");
}

#[test]
fn a_file_that_is_no_mod_and_a_mod_that_doesn_t_start_are_told() {
    let mut f = Fixture::new();
    let told = pick(&mut f, "/holiday.slothmod");
    assert!(matches!(&told[..], [Event::Error { message, .. }] if message.contains("no mod.json")));
    pick(&mut f, "/broken.slothmod");
    f.send(Intent::Answer(Answer::InstallMod(true)));
    wait(&mut f, |f| {
        f.session
            .mods()
            .first()
            .is_some_and(|m| !m.problem.is_empty())
    });
    assert!(row(&f).on);
    assert_eq!(row(&f).may, "Nothing with your map or library");
}

#[test]
fn switched_off_its_tool_and_commands_go_and_select_is_active_again() {
    let mut f = with_cave();
    f.send(Intent::SelectTool("mod:cave:dig".into()));
    assert_eq!(f.session.active_tool().unwrap().name, "Dig");
    f.send(Intent::SwitchMod {
        id: "cave".into(),
        on: false,
    });
    assert!(!has_tool(&f) && commands(&f).is_empty() && !row(&f).on);
    assert!(f.session.active_tool().is_none_or(|t| t.id == SELECT_TOOL));
    f.send(Intent::SwitchMod {
        id: "cave".into(),
        on: true,
    });
    wait(&mut f, has_tool);
    // Off again before it has started: it doesn't come after all.
    for on in [false, true, false] {
        f.send(Intent::SwitchMod {
            id: "cave".into(),
            on,
        });
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    f.send(Intent::Poll);
    assert!(!has_tool(&f));
}

#[test]
fn a_mod_s_command_says_what_it_did_or_how_it_failed() {
    let mut f = with_cave();
    f.send(Intent::RunCommand("mod:cave:dig-all".into()));
    assert_eq!(f.session.take_status().as_deref(), Some("Dug 3 caves"));
    let told = f.send(Intent::RunCommand("mod:cave:fail".into()));
    assert!(
        matches!(&told[..], [Event::Error { title, message }] if title == "Fail" && message.contains("too deep"))
    );
    assert_eq!(commands(&f), ["Dig it all", "Fail"], "still there");
}

#[test]
fn what_is_on_and_allowed_is_kept_in_the_settings() {
    let mut f = with_cave();
    let mut stored = Settings::default();
    f.session.store_settings(&mut stored);
    assert_eq!(stored.layout["mods"], "cave edit-map");

    let restarted = |settings: &Settings| {
        let mut g = Fixture::new();
        g.mods.install(Path::new("/cave.slothmod")).unwrap();
        g.session.restore_settings(settings);
        g
    };
    let mut g = restarted(&stored);
    wait(&mut g, has_tool);
    // A mod put into the folder by something else stays off.
    let h = restarted(&Settings::default());
    assert!(!row(&h).on);
    // One whose file wants more than was allowed doesn't run.
    let mut i = Fixture::new();
    i.mods.install(Path::new("/cave-2.slothmod")).unwrap();
    i.session.restore_settings(&stored);
    wait(&mut i, |f| !row(f).problem.is_empty());
    assert!(!has_tool(&i));

    let asked = f.send(Intent::RemoveMod("cave".into()));
    assert!(
        matches!(asked[..], [Event::AskRemoveMod { .. }]),
        "{asked:?}"
    );
    f.send(Intent::Answer(Answer::RemoveMod(false)));
    assert!(has_tool(&f), "kept");
    f.send(Intent::RemoveMod("cave".into()));
    f.send(Intent::Answer(Answer::RemoveMod(true)));
    assert!(f.session.mods().is_empty() && !has_tool(&f));
    assert!(f.mods.installed().is_empty());
}
