//! Imports packs into an asset library from the command line (development aid).
//!
//! `cargo run --release -p mapsloth-adapter-assets --example import -- <library dir> <pack or folder>...`

use std::path::PathBuf;

use mapsloth_adapter_assets::SqliteAssetLibrary;
use mapsloth_application::{ports::AssetLibrary, progress::unwatched};

fn main() {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let dir = args
        .next()
        .expect("usage: import <library dir> <pack or folder>...");
    let mut library = SqliteAssetLibrary::open(&dir).expect("open library");
    let start = std::time::Instant::now();
    for source in args {
        match library.import(&source, &mut unwatched) {
            Ok(r) => println!(
                "{}: {} assets ({} new)",
                r.pack.name, r.pack.assets, r.new_assets
            ),
            Err(e) => eprintln!("{}: {e}", source.display()),
        }
    }
    println!("done in {:.1} s", start.elapsed().as_secs_f32());
}
