//! Where assets are stored on disk (ADR-0095): the inspector's File row
//! for the selected objects' asset (or the Place tool's picked one), the library's right-click popup, and
//! opening the system's file manager at a file.

use std::{
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use mapsloth_application::{ports::AssetLocation, selection};
use mapsloth_domain::scene::ContentHash;
use slint::{ModelRc, SharedString, VecModel};

use crate::{MainWindow, Shared, State, generated::AssetPlace, hosted, with_state};

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_locate_asset(with_state(ui, state, |ui, s, hash: SharedString| {
        let Some(hash) = ContentHash::parse(&hash) else {
            return;
        };
        ui.set_located_name(s.assets.name(&hash).into());
        ui.set_located_places(places(s, &hash));
        ui.set_located_shown(true);
    }));
    ui.on_reveal_file(with_state(ui, state, |_, s, file: SharedString| {
        let file = PathBuf::from(file.as_str());
        if let Err(e) = reveal(&file) {
            s.status = format!("Could not open the file manager: {e}");
        }
    }));
}

/// The inspector's File row: where the selected objects' asset is stored,
/// when they all show one; else, with the Place tool, where the asset
/// picked in the library is.
pub fn show_selection_file(ui: &MainWindow, s: &State) {
    let selected = selection::selection_asset(s.session.document().scene(), s.session.selection());
    let picked = selected.is_none() && ui.get_tool().as_str() == hosted::PLACE;
    let asset = if picked {
        s.session.picked_asset().cloned()
    } else {
        selected
    };
    let shown = (asset, picked);
    if s.located.borrow().as_ref() == Some(&shown) {
        return;
    }
    let (asset, picked) = &shown;
    let (places, title) = match asset {
        Some(hash) if *picked => (
            places(s, hash),
            format!("Picked asset: {}", s.assets.name(hash)),
        ),
        Some(hash) => (places(s, hash), "File".to_string()),
        None => (ModelRc::default(), String::new()),
    };
    ui.set_inspector_places(places);
    ui.set_inspector_places_title(title.into());
    *s.located.borrow_mut() = Some(shown);
}

/// Where `hash` is stored, as rows for [`AssetPlace`] lists.
fn places(s: &State, hash: &ContentHash) -> ModelRc<AssetPlace> {
    let found = s
        .assets
        .library
        .borrow()
        .locations(hash)
        .unwrap_or_default();
    ModelRc::new(VecModel::from(
        found.iter().map(place).collect::<Vec<AssetPlace>>(),
    ))
}

fn place(l: &AssetLocation) -> AssetPlace {
    AssetPlace {
        pack: l.pack_name.clone().into(),
        file: l.file.to_string_lossy().to_string().into(),
        inside: l.inside.clone().unwrap_or_default().into(),
    }
}

/// Opens the system's file manager at `file`, selected where it can:
/// on Linux through the freedesktop file manager interface (falling back
/// to opening its folder), on Windows with Explorer.
fn reveal(file: &Path) -> io::Result<()> {
    if !file.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} isn't there any more", file.display()),
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer wants the path quoted after the comma, not the whole
        // argument, so it is passed as written.
        let select = format!("/select,\"{}\"", file.display());
        spawn(Command::new("explorer").raw_arg(select))
    }
    #[cfg(not(windows))]
    {
        let folder = file.parent().unwrap_or(file).to_path_buf();
        let uri = file_uri(file);
        // Wait in the background: the file manager may take a moment, and
        // without one (no D-Bus service) the folder is opened instead.
        std::thread::spawn(move || {
            let shown = Command::new("dbus-send")
                .args([
                    "--session",
                    "--print-reply",
                    "--dest=org.freedesktop.FileManager1",
                    "--type=method_call",
                    "/org/freedesktop/FileManager1",
                    "org.freedesktop.FileManager1.ShowItems",
                ])
                .arg(format!("array:string:{uri}"))
                .arg("string:")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if !shown {
                let _ = Command::new("xdg-open")
                    .arg(&folder)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        });
        Ok(())
    }
}

#[cfg(windows)]
fn spawn(command: &mut Command) -> io::Result<()> {
    let mut child = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Reap it in the background (Explorer's exit code means nothing).
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// `path` as a `file://` URI: bytes other than unreserved ones and `/`
/// percent-encoded.
#[cfg(not(windows))]
fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let bytes = path.as_os_str().as_bytes().to_vec();
    let mut uri = String::from("file://");
    for b in bytes {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            uri.push(b as char);
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn file_uris_encode_what_isn_t_plain() {
        assert_eq!(
            file_uri(Path::new("/packs/Forest Kit/Bäume,1.png")),
            "file:///packs/Forest%20Kit/B%C3%A4ume%2C1.png"
        );
    }
}
