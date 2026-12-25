//! The scenario runners for the session and the desktop window (ADR-0099,
//! ADR-0108): every `scenarios/*.scenario`, run with the real tools and
//! adapters as the composition roots wire them (`mapsloth-wiring`, into a
//! temporary folder). Android's runner is `ScenarioTest` in `android/`.
//!
//! A crate of its own, like a composition root: the session and the UI
//! crates may not name the tools or the adapters, and stay so.

#[cfg(test)]
mod desktop;
#[cfg(test)]
mod session;

#[cfg(test)]
use std::path::Path;

#[cfg(test)]
use mapsloth_session::scenario::{self, Scenario};
#[cfg(test)]
use mapsloth_wiring::Dirs;

/// Every scenario in the repository.
#[cfg(test)]
fn all() -> Vec<Scenario> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
    let all = scenario::all(&dir).expect("the scenarios read");
    assert!(!all.is_empty(), "no scenarios in {}", dir.display());
    all
}

/// Makes the runner's maps folder, with the scenario packs and an example mod in it.
#[cfg(test)]
fn prepare(folder: &Path) {
    std::fs::create_dir_all(folder).expect("the maps folder");
    let packs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios/packs");
    for entry in std::fs::read_dir(packs)
        .expect("the scenario packs")
        .flatten()
    {
        std::fs::copy(entry.path(), folder.join(entry.file_name())).expect("a pack copied");
    }
    let example =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/built/round-room.slothmod");
    std::fs::copy(example, folder.join("round-room.slothmod")).expect("a mod copied");
}

/// The platform directories, in `root`.
#[cfg(test)]
fn dirs(root: &Path) -> Dirs {
    Dirs {
        data: root.join("data"),
        config: root.join("config"),
        assets: root.join("assets"),
        mods: root.join("mods"),
    }
}
