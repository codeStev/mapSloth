//! Where assets are stored on disk (ADR-0095): the inspector's File row
//! for the selected objects' asset (or the Place tool's picked one), the library's right-click popup, and
//! opening the system's file manager at a file.

use std::{
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use mapsloth_session::app::AssetLocation;
use mapsloth_session::domain::scene::ContentHash;
use mapsloth_session::{asset_locations, asset_name};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    MainWindow, Shared, State,
    generated::{AssetPlace, InspectorState, LibraryState},
    with_state,
};

pub fn connect(ui: &MainWindow, state: &Shared) {
    ui.global::<LibraryState>().on_locate_asset(with_state(
        ui,
        state,
        |ui, s, hash: SharedString| {
            let Some(hash) = ContentHash::parse(&hash) else {
                return;
            };
            let name = asset_name(s.assets.library.borrow().as_ref(), &hash);
            ui.global::<LibraryState>().set_located_name(name.into());
            ui.global::<LibraryState>()
                .set_located_places(places(s, &hash));
            ui.global::<LibraryState>().set_located_shown(true);
        },
    ));
    ui.global::<LibraryState>().on_reveal_file(with_state(
        ui,
        state,
        |_, s, file: SharedString| {
            let file = PathBuf::from(file.as_str());
            if let Err(e) = reveal(&file) {
                s.status = format!("Could not open the file manager: {e}");
            }
        },
    ));
}

/// The inspector's File row the session asks for (ADR-0098): where the
/// selected objects' asset, or the asset being placed, is stored. The
/// library is asked only when the row changes.
pub fn show_selection_file(ui: &MainWindow, s: &State) {
    let row = s.session.file_row();
    if s.located.borrow().as_ref() == Some(&row) {
        return;
    }
    let (places, title) = match &row {
        Some(row) => {
            let library = s.assets.library.borrow();
            let title = s.session.file_row_title(row, library.as_ref());
            drop(library);
            (places(s, row.asset()), title)
        }
        None => (ModelRc::default(), String::new()),
    };
    ui.global::<InspectorState>().set_places(places);
    ui.global::<InspectorState>().set_places_title(title.into());
    *s.located.borrow_mut() = Some(row);
}

/// Where `hash` is stored, as rows for [`AssetPlace`] lists.
fn places(s: &State, hash: &ContentHash) -> ModelRc<AssetPlace> {
    let found = asset_locations(s.assets.library.borrow().as_ref(), hash);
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
pub fn reveal(file: &Path) -> io::Result<()> {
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

/// Opens `folder` in the system's file manager.
pub fn open_folder(folder: &Path) -> io::Result<()> {
    if !folder.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} isn't there", folder.display()),
        ));
    }
    let opener = if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    spawn(Command::new(opener).arg(folder))
}

fn spawn(command: &mut Command) -> io::Result<()> {
    let mut child = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Reap it in the background (the exit code means nothing: Explorer's).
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
