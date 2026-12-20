//! The levels below an upper level, shown under it (like Foundry shows
//! them): baked on a background thread whenever they change, then handed
//! to the renderer as an underlay. The "Levels below" toggle hides them.

use std::sync::{Arc, Mutex};

use mapsloth_application::{
    bake::{BakeOptions, BelowKey, LibraryLookup, bake_below, below_key},
    ports::{DecodedImage, Underlay},
};
use mapsloth_domain::geometry::Point;
use slint::ComponentHandle;

use crate::{MainWindow, State};

/// Longest side of the underlay image, in pixels.
const MAX_SIDE: f64 = 4096.0;
/// Pixels per cell at most (more doesn't show at usual zoom levels).
const MAX_PPC: f64 = 64.0;

/// A finished bake: the key it was made for and its image.
type Done = Arc<Mutex<Option<(BelowKey, Option<DecodedImage>)>>>;

/// The underlay and the bake behind it.
#[derive(Default)]
pub struct Below {
    /// Scene state last looked at (to skip comparing keys every frame).
    seen: Option<(u64, u64)>,
    /// What the current (or running) bake is for.
    key: Option<BelowKey>,
    image: Option<DecodedImage>,
    revision: u64,
    running: bool,
    done: Done,
}

impl Below {
    /// The underlay to draw, if the toggle is on and there is one.
    pub fn underlay(&self, on: bool) -> Option<Underlay<'_>> {
        let image = self.image.as_ref().filter(|_| on)?;
        Some(Underlay {
            image,
            revision: self.revision,
        })
    }
}

fn pixels_per_cell(size: Point) -> u32 {
    (MAX_SIDE / size.x.max(size.y).max(1.0)).clamp(4.0, MAX_PPC) as u32
}

/// Takes a finished bake and starts a new one if the levels below changed.
pub fn update(ui: &MainWindow, s: &mut State) {
    let finished = s.below.done.lock().ok().and_then(|mut d| d.take());
    if let Some((key, image)) = finished {
        s.below.running = false;
        if s.below.key.as_ref() == Some(&key) {
            s.below.image = image;
            s.below.revision += 1;
        }
        // Look again: the levels below may have changed meanwhile.
        s.below.seen = None;
    }
    if !ui.get_levels_below() {
        return;
    }
    let state = (
        s.session.document().generation(),
        s.session.document().editor().revision(),
    );
    if s.below.seen == Some(state) || s.below.running {
        return;
    }
    s.below.seen = Some(state);
    let key = below_key(s.session.document().scene());
    if key == s.below.key {
        return;
    }
    s.below.key = key.clone();
    let Some(key) = key else {
        s.below.image = None;
        return;
    };
    s.below.running = true;
    let scene = s.session.document().scene().clone();
    let open_library = s.services.open_library.clone();
    let images = Arc::clone(&s.services.images);
    let done = Arc::clone(&s.below.done);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let image = open_library().ok().and_then(|library| {
            let lookup = LibraryLookup::new(library.as_ref());
            let options = BakeOptions {
                pixels_per_cell: pixels_per_cell(scene.size),
            };
            bake_below(&scene, &lookup, images.as_ref(), options)
                .ok()
                .flatten()
                .map(|b| b.image)
        });
        if let Ok(mut d) = done.lock() {
            *d = Some((key, image));
        }
        let _ = weak.upgrade_in_event_loop(|ui| ui.window().request_redraw());
    });
}
