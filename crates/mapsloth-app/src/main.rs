//! MapSloth application binary: composition root wiring adapters to ports.
//!
//! Usage: `mapsloth-app [map.slothmap]`

use std::{path::PathBuf, process::ExitCode};

use mapsloth_adapter_file::FileSceneRepository;
use mapsloth_application::ports::IdGenerator;
use mapsloth_render::GlViewport;
use mapsloth_ui_slint::{Services, run};
use uuid::Uuid;

/// Random UUIDv4 ids for everything created in the app.
struct RandomIdGenerator;

impl IdGenerator for RandomIdGenerator {
    fn next_id(&mut self) -> u128 {
        Uuid::new_v4().as_u128()
    }
}

fn main() -> ExitCode {
    let open = std::env::args_os().nth(1).map(PathBuf::from);
    let services = Services {
        repository: Box::new(FileSceneRepository),
        ids: Box::new(RandomIdGenerator),
        viewport: Box::new(GlViewport::default()),
    };
    match run(services, open) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mapsloth: {e}");
            ExitCode::FAILURE
        }
    }
}
