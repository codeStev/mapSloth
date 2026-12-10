//! *VTT connections* (ADR-0077): the connections the export dialog sends
//! with, each a link (e.g. Foundry VTT) with a name, its relay's address
//! and API key; *Check connection* asks the relay for its worlds.

use std::sync::Arc;

use mapsloth_plugin_api::{LinkError, World};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use mapsloth_application::secrets::Kept;

use mapsloth_domain::door::DoorSound;

use super::{Answer, LINK, NAME, SMALLER, URL, Vtt, answer, label, targets};
use crate::{MainWindow, Shared, State, action};

/// The dialog from the state: the connections, the one shown and its
/// fields (a kept key is never shown).
fn show(ui: &MainWindow, s: &State) {
    let all = s.vtt.connections();
    let index = show_names(ui, s);
    let conn = index.and_then(|i| all.get(i));
    ui.set_conn_name(conn.map(|c| s.vtt.name(c)).unwrap_or_default().into());
    ui.set_conn_kind(
        conn.map(|c| c.link.name().to_string())
            .unwrap_or_default()
            .into(),
    );
    ui.set_conn_url(
        conn.map(|c| s.vtt.option(&c.id, URL))
            .unwrap_or_default()
            .into(),
    );
    ui.set_conn_smaller(conn.is_some_and(|c| s.vtt.option(&c.id, SMALLER) == "1"));
    ui.set_conn_key(SharedString::new());
    let kept = conn.and_then(|c| s.vtt.kept(&c.id));
    ui.set_conn_has_key(kept.is_some());
    ui.set_conn_kept(
        match kept {
            Some(Kept::PasswordStore) => "In the password store",
            Some(Kept::File) => "In a file (no password store)",
            None => "",
        }
        .into(),
    );
    ui.set_export_targets(ModelRc::new(VecModel::from(targets(s))));
}

/// The connections' names in the menu, the one being edited picked; its
/// index.
fn show_names(ui: &MainWindow, s: &State) -> Option<usize> {
    let all = s.vtt.connections();
    let names: Vec<SharedString> = all.iter().map(|c| s.vtt.name(c).into()).collect();
    ui.set_conn_names(ModelRc::new(VecModel::from(names)));
    let index = s
        .vtt
        .editing
        .as_ref()
        .and_then(|id| all.iter().position(|c| &c.id == id));
    ui.set_conn_index(index.map_or(-1, |i| i32::try_from(i).unwrap_or(-1)));
    index
}

/// Takes the fields into the connection shown: name and address into the
/// settings, a newly typed key into its file (the field is cleared).
fn apply(ui: &MainWindow, s: &mut State) {
    let Some(id) = s.vtt.editing.clone() else {
        return;
    };
    if s.vtt.conn(&id).is_none() {
        return;
    }
    let name = ui.get_conn_name().trim().to_string();
    if s.vtt.option(&id, NAME) != name {
        s.vtt.set_option(&id, NAME, name);
        show_names(ui, s);
    }
    let smaller = if ui.get_conn_smaller() { "1" } else { "" };
    s.vtt.set_option(&id, SMALLER, smaller.into());
    let url = ui.get_conn_url().trim().trim_end_matches('/').to_string();
    if s.vtt.option(&id, URL) != url {
        // Another relay: its worlds are listed again.
        if s.vtt.worlds_of.as_deref() == Some(id.as_str()) {
            s.vtt.worlds_of = None;
        }
        s.vtt.set_option(&id, URL, url);
    }
    let typed = ui.get_conn_key().trim().to_string();
    if !typed.is_empty() {
        match s.vtt.set_key(&id, &typed) {
            Ok(kept) => {
                ui.set_conn_key(SharedString::new());
                ui.set_conn_has_key(true);
                ui.set_conn_kept(
                    match kept {
                        Kept::PasswordStore => "In the password store",
                        Kept::File => "In a file (no password store)",
                    }
                    .into(),
                );
                if s.vtt.worlds_of.as_deref() == Some(id.as_str()) {
                    s.vtt.worlds_of = None;
                }
            }
            Err(e) => ui.set_conn_note(format!("Could not keep the API key: {e}").into()),
        }
    }
    ui.set_export_targets(ModelRc::new(VecModel::from(targets(s))));
}

/// An id for a new connection of link `link`: the link's id, else with a
/// number (`foundry`, `foundry-2`, …).
fn new_id(s: &State, link: &str) -> String {
    let taken = |id: &str| s.vtt.options.contains_key(id);
    if !taken(link) {
        return link.to_string();
    }
    (2..)
        .map(|n| format!("{link}-{n}"))
        .find(|id| !taken(id))
        .unwrap_or_default()
}

fn opened(ui: &MainWindow, s: &mut State) {
    let all = s.vtt.connections();
    let kept = s
        .vtt
        .editing
        .as_ref()
        .is_some_and(|id| all.iter().any(|c| &c.id == id));
    if !kept {
        s.vtt.editing = all.first().map(|c| c.id.clone());
    }
    ui.set_conn_note(
        if all.is_empty() {
            "No connection yet: add one."
        } else {
            ""
        }
        .into(),
    );
    show(ui, s);
}

fn picked(ui: &MainWindow, s: &mut State) {
    apply(ui, s);
    let index = usize::try_from(ui.get_conn_index()).ok();
    s.vtt.editing = index
        .and_then(|i| s.vtt.connections().into_iter().nth(i))
        .map(|c| c.id);
    ui.set_conn_note(SharedString::new());
    show(ui, s);
}

fn add(ui: &MainWindow, s: &mut State) {
    apply(ui, s);
    let Some(link) = s.vtt.links.first().cloned() else {
        return;
    };
    let id = new_id(s, link.id());
    let count = s
        .vtt
        .connections()
        .iter()
        .filter(|c| Arc::ptr_eq(&c.link, &link))
        .count();
    let name = match count {
        0 => link.name().to_string(),
        n => format!("{} {}", link.name(), n + 1),
    };
    s.vtt.set_option(&id, LINK, link.id().to_string());
    s.vtt.set_option(&id, NAME, name);
    s.vtt.editing = Some(id);
    ui.set_conn_note(
        "Enter the relay's address and its API key, then check the connection.".into(),
    );
    show(ui, s);
}

/// Removes connection `id`: its settings and its key, wherever it is kept
/// (password store and file). The settings go even if the key can't.
pub(super) fn remove_connection(vtt: &mut Vtt, id: &str) -> Result<(), String> {
    let removed = vtt.delete_key(id);
    vtt.options.remove(id);
    if vtt.worlds_of.as_deref() == Some(id) {
        vtt.worlds_of = None;
        vtt.worlds.clear();
    }
    removed
}

/// *Remove*: the connection shown, with its key.
fn remove(ui: &MainWindow, s: &mut State) {
    let Some(id) = s.vtt.editing.take() else {
        return;
    };
    let Some(conn) = s.vtt.conn(&id) else {
        return;
    };
    let name = s.vtt.name(&conn);
    let removed = remove_connection(&mut s.vtt, &id);
    s.vtt.editing = s.vtt.connections().first().map(|c| c.id.clone());
    // The export dialog's target may have moved.
    ui.set_export_target(0);
    ui.set_conn_note(
        match removed {
            Ok(()) => format!("“{name}” removed, with its API key."),
            Err(e) => format!("“{name}” removed; its API key could not be deleted: {e}"),
        }
        .into(),
    );
    show(ui, s);
}

/// *Forget*: removes the shown connection's kept key.
fn forget(ui: &MainWindow, s: &mut State) {
    let Some(id) = s.vtt.editing.clone() else {
        return;
    };
    let note = match s.vtt.delete_key(&id) {
        Ok(()) => {
            if s.vtt.worlds_of.as_deref() == Some(id.as_str()) {
                s.vtt.worlds_of = None;
                s.vtt.worlds.clear();
            }
            "The API key was removed. Enter one to send again.".to_string()
        }
        Err(e) => format!("Could not remove the API key: {e}"),
    };
    show(ui, s);
    ui.set_conn_note(note.into());
}

/// *Check connection*: asks the relay for its worlds in the background.
fn check(ui: &MainWindow, s: &mut State) {
    apply(ui, s);
    let Some(conn) = s.vtt.editing.clone().and_then(|id| s.vtt.conn(&id)) else {
        return;
    };
    // In this dialog: what to fill in, not where.
    let connection = match s.vtt.connection(&conn.id) {
        Ok(c) => c,
        Err(_) if s.vtt.option(&conn.id, URL).is_empty() => {
            ui.set_conn_note("Enter the relay's address first, e.g. http://host:3010".into());
            return;
        }
        Err(_) if s.vtt.key(&conn.id).is_none() => {
            ui.set_conn_note("Enter the relay's API key first".into());
            return;
        }
        Err(e) => {
            ui.set_conn_note(capitalized(&e).into());
            return;
        }
    };
    ui.set_conn_busy(true);
    ui.set_conn_note("Checking…".into());
    let (weak, inbox) = (ui.as_weak(), s.vtt.inbox.clone());
    std::thread::spawn(move || {
        let result = conn.link.worlds(&connection);
        // Door sound previews come from the VTT, through the relay
        // (ADR-0086): tried in the first open world.
        let open = result
            .as_ref()
            .ok()
            .and_then(|worlds| worlds.iter().find(|w| w.online));
        let sounds = match open {
            Some(world) => conn
                .link
                .door_sound(&connection, &world.id, DoorSound::WoodBasic)
                .map(|_| ())
                .map_err(|e| e.to_string()),
            None => Err("open a world as GM to check them".into()),
        };
        answer(&inbox, &weak, Answer::Probed(conn.id, result, sounds));
    });
}

/// A check's answer: shown if its connection is still the one shown; the
/// worlds it found serve the export dialog too.
pub(super) fn probed(
    ui: &MainWindow,
    s: &mut State,
    id: &str,
    result: &Result<Vec<World>, LinkError>,
    sounds: &Result<(), String>,
) {
    ui.set_conn_busy(false);
    if let Ok(worlds) = result {
        s.vtt.worlds = worlds.clone();
        s.vtt.worlds_of = Some(id.to_string());
    }
    if s.vtt.editing.as_deref() == Some(id) {
        let mut note = probe_note(result);
        if result.is_ok() {
            note.push_str(&match sounds {
                Ok(()) => " Door sound previews: available.".to_string(),
                Err(e) => format!(" Door sound previews: not available ({e})."),
            });
        }
        ui.set_conn_note(note.into());
    }
}

/// What *Check connection* says.
fn probe_note(result: &Result<Vec<World>, LinkError>) -> String {
    match result {
        Ok(worlds) if worlds.is_empty() => {
            "Connected. The relay reaches no world yet: open one with the REST API module as GM."
                .into()
        }
        Ok(worlds) => {
            let open = worlds.iter().filter(|w| w.online).count();
            let list: Vec<String> = worlds.iter().map(label).collect();
            format!(
                "Connected. {} world{}, {open} open: {}.",
                worlds.len(),
                if worlds.len() == 1 { "" } else { "s" },
                list.join(", ")
            )
        }
        Err(e) => format!("Not connected: {e}."),
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

pub(super) fn connect(ui: &MainWindow, state: &Shared) {
    ui.on_conn_opened(action(ui, state, opened));
    ui.on_conn_picked(action(ui, state, picked));
    ui.on_conn_add(action(ui, state, add));
    ui.on_conn_remove(action(ui, state, remove));
    ui.on_conn_forget_key(action(ui, state, forget));
    ui.on_conn_check(action(ui, state, check));
    ui.on_conn_apply(action(ui, state, apply));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(title: &str, online: bool) -> World {
        World {
            id: title.into(),
            world: title.into(),
            title: title.into(),
            version: "14.367".into(),
            system: "D&D".into(),
            online,
        }
    }

    #[test]
    fn the_check_says_which_worlds_the_relay_reaches() {
        let worlds = vec![world("Dev", true), world("Campaign", false)];
        assert_eq!(
            probe_note(&Ok(worlds)),
            "Connected. 2 worlds, 1 open: Dev (Foundry 14.367), Campaign (Foundry 14.367) – offline."
        );
        assert_eq!(
            probe_note(&Err(LinkError::Refused("bad key".into()))),
            "Not connected: the relay refused the API key: bad key."
        );
        assert!(probe_note(&Ok(Vec::new())).starts_with("Connected. The relay reaches no world"));
    }

    #[test]
    fn messages_start_with_a_capital() {
        assert_eq!(capitalized("this connection"), "This connection");
        assert_eq!(capitalized(""), "");
    }
}
