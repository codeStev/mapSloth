//! Scenarios of packaging a collection for a VTT (ADR-0132).

use std::{fs, path::Path, sync::Arc};

use mapsloth_plugin_api::{
    ExportError, Exporter, ImageFormat, MapPackage, MapPackager, PackageInfo, PackagedMap,
};

use crate::{
    ActivityState, Answer, Event, Intent, PathRequest,
    collections_tests::{campaign, status},
    tests::{Fixture, NoteExporter},
};

/// Writes a line for each map: its categories, name and levels.
#[derive(Default)]
pub(crate) struct NoteMapPackager {
    maps: Arc<NoteExporter>,
}

struct Lines {
    path: std::path::PathBuf,
    text: String,
}

impl MapPackager for NoteMapPackager {
    fn name(&self) -> &str {
        "Note module"
    }
    fn extension(&self) -> &str {
        "zip"
    }
    fn exporter(&self) -> &dyn Exporter {
        self.maps.as_ref()
    }
    fn with_images(&self, _: ImageFormat) -> Arc<dyn MapPackager> {
        Arc::new(Self {
            maps: Arc::clone(&self.maps),
        })
    }
    fn start(&self, about: &PackageInfo, path: &Path) -> Result<Box<dyn MapPackage>, ExportError> {
        Ok(Box::new(Lines {
            path: path.into(),
            text: format!("{}\n", about.name),
        }))
    }
}

impl MapPackage for Lines {
    fn add(&mut self, map: &PackagedMap) -> Result<(), ExportError> {
        let place = map.categories.join("/");
        let levels = map.baked.levels.len();
        self.text += &format!("{place}:{} {levels}\n", map.scene.name);
        Ok(())
    }
    fn finish(self: Box<Self>) -> Result<(), ExportError> {
        fs::write(&self.path, &self.text).map_err(|e| ExportError::Io(e.to_string()))
    }
}

fn package(f: &mut Fixture, to: &Path) -> Vec<Event> {
    let asked = f.send(Intent::PackageCollection { images: 0, ppc: 50 });
    let [Event::AskPath(PathRequest::Save { suggested, filter })] = asked.as_slice() else {
        panic!("asks where to: {asked:?}");
    };
    assert_eq!(suggested, "campaign.zip");
    assert_eq!(filter.name, "Note module");
    f.send(Intent::Answer(Answer::Path(Some(to.into()))))
}

/// Polls until the package is done; what the UI is told then.
fn finished(f: &mut Fixture) -> Vec<Event> {
    let mut news = Vec::new();
    let mut jobs = 1;
    while f.session.exporting() {
        news = f.wait_for_jobs(jobs);
        jobs += 1;
    }
    news
}

#[test]
fn a_collection_is_packaged_as_it_is_now() {
    let mut f = campaign(&["gate", "inn"]);
    f.send(Intent::AddCollectionCategory("City".into()));
    // In the category: a map with a level not saved yet.
    f.send(Intent::PickCollectionRow(3));
    f.send(Intent::MoveInCollection(1));
    f.send(Intent::AddLevel { below: false });
    let view = f.session.package_view(50).unwrap();
    assert_eq!(
        (view.collection.as_str(), view.format.as_str()),
        ("campaign", "Note module")
    );
    assert_eq!(
        view.summary,
        [
            "2 maps in one .zip file (50 px per cell)",
            "Every map becomes a scene, in folders like the categories",
            "1 map with unsaved changes: they go along",
        ]
    );
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("war.zip");
    assert_eq!(package(&mut f, &to), vec![]);
    let a = f.activity();
    assert_eq!(a.title, "Note module: campaign");
    assert_eq!(a.text, "Packaging 2 maps at 50 px per cell…");
    f.send(Intent::PackageCollection { images: 0, ppc: 50 });
    assert_eq!(status(&mut f), "An export is still running");
    let news = finished(&mut f);
    assert_eq!(news, []);
    assert_eq!(f.activity().files, std::slice::from_ref(&to));
    assert_eq!(
        fs::read_to_string(&to).unwrap(),
        "campaign\nCity:inn 2\n:gate 1\n"
    );
    assert_eq!(
        f.activity().text,
        format!("Packaged 2 maps into {}", to.display())
    );
}

#[test]
fn nothing_is_packaged_without_maps_or_where_it_cannot_be_written() {
    let mut f = campaign(&[]);
    assert_eq!(f.send(Intent::PackageCollection { images: 0, ppc: 50 }), []);
    assert_eq!(status(&mut f), "The collection has no maps yet");

    let mut f = campaign(&["gate"]);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a file");
    fs::write(&file, "").unwrap();
    package(&mut f, &file.join("war.zip"));
    let news = finished(&mut f);
    assert_eq!(news, []);
    assert_eq!(f.activity().state, ActivityState::Failed);
    assert!(!f.session.exporting());
}
