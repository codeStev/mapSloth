//! *VTT connections* (ADR-0077): the connections the send dialog sends
//! with, each a link (e.g. Foundry VTT) with a name, its relay's address
//! and API key; *Check connection* asks the relay for its worlds.

use std::sync::Arc;

use mapsloth_application::secrets::Kept;
use mapsloth_domain::door::DoorSound;
use mapsloth_plugin_api::{LinkError, World};

use super::{LINK, NAME, SMALLER, URL, Vtt, label};
use crate::{Event, Session};

/// What the connection fields hold (a typed key is taken and cleared; a
/// kept one is never shown).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnForm {
    /// The connection's name.
    pub name: String,
    /// Its relay's address.
    pub url: String,
    /// A newly typed API key (empty: keep the one kept).
    pub key: String,
    /// Opaque images go smaller, as JPEG (ADR-0079).
    pub smaller: bool,
}

/// What *VTT connections* shows (the fields come with
/// [`Event::FillConnFields`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnView {
    /// The connections, by name.
    pub names: Vec<String>,
    /// The one shown.
    pub index: Option<usize>,
    /// Its link's name ("Foundry VTT").
    pub kind: String,
    /// Where its key is kept (empty: none is).
    pub kept: String,
    /// What the dialog says.
    pub note: String,
    /// Its check runs.
    pub busy: bool,
}

fn kept_text(kept: Option<Kept>) -> String {
    match kept {
        Some(Kept::PasswordStore) => "In the password store",
        Some(Kept::Encrypted) => "Encrypted on this device",
        Some(Kept::File) => "In a file (no password store)",
        None => "",
    }
    .into()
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

impl Vtt {
    /// An id for a new connection of link `link`: the link's id, else
    /// with a number (`foundry`, `foundry-2`, …).
    fn new_id(&self, link: &str) -> String {
        let taken = |id: &str| self.options.contains_key(id);
        if !taken(link) {
            return link.to_string();
        }
        (2..)
            .map(|n| format!("{link}-{n}"))
            .find(|id| !taken(id))
            .unwrap_or_default()
    }

    /// Removes connection `id`: its settings and its key, wherever it is
    /// kept. The settings go even if the key can't.
    fn remove_connection(&mut self, id: &str) -> Result<(), String> {
        let removed = self.delete_key(id);
        self.options.remove(id);
        if self.worlds_of.as_deref() == Some(id) {
            self.worlds_of = None;
            self.worlds.clear();
        }
        removed
    }

    /// The other relay or key of connection `id`: its worlds are listed
    /// again.
    fn forget_worlds_of(&mut self, id: &str) {
        if self.worlds_of.as_deref() == Some(id) {
            self.worlds_of = None;
        }
    }
}

impl Session {
    /// What *VTT connections* shows.
    pub fn conn_view(&self) -> ConnView {
        let vtt = &self.vtt;
        let all = vtt.connections();
        let index = vtt
            .editing
            .as_ref()
            .and_then(|id| all.iter().position(|c| &c.id == id));
        let conn = index.and_then(|i| all.get(i));
        ConnView {
            names: all.iter().map(|c| vtt.name(c)).collect(),
            index,
            kind: conn.map(|c| c.link.name().to_string()).unwrap_or_default(),
            kept: kept_text(conn.and_then(|c| vtt.kept(&c.id))),
            note: vtt.conn_note.clone(),
            busy: vtt.conn_busy,
        }
    }

    /// The fields of the connection shown, for the dialog.
    fn fill_conn_fields(&mut self) {
        let vtt = &self.vtt;
        let conn = vtt.editing.as_ref().and_then(|id| vtt.conn(id));
        self.events.push_back(Event::FillConnFields {
            name: conn.as_ref().map(|c| vtt.name(c)).unwrap_or_default(),
            url: conn
                .as_ref()
                .map(|c| vtt.option(&c.id, URL))
                .unwrap_or_default(),
            smaller: conn
                .as_ref()
                .is_some_and(|c| vtt.option(&c.id, SMALLER) == "1"),
        });
        self.vtt_changed();
    }

    /// Takes the fields into the connection shown: name and address into
    /// the settings, a newly typed key into the secret store.
    pub(crate) fn conn_apply(&mut self, form: &ConnForm) {
        let Some(id) = self.vtt.editing.clone() else {
            return;
        };
        if self.vtt.conn(&id).is_none() {
            return;
        }
        let vtt = &mut self.vtt;
        vtt.set_option(&id, NAME, form.name.trim().to_string());
        let smaller = if form.smaller { "1" } else { "" };
        vtt.set_option(&id, SMALLER, smaller.into());
        let url = form.url.trim().trim_end_matches('/').to_string();
        if vtt.option(&id, URL) != url {
            vtt.forget_worlds_of(&id);
            vtt.set_option(&id, URL, url);
        }
        let typed = form.key.trim();
        if !typed.is_empty() {
            match vtt.set_key(&id, typed) {
                Ok(_) => {
                    vtt.forget_worlds_of(&id);
                    self.events.push_back(Event::ConnKeyTaken);
                }
                Err(e) => vtt.conn_note = format!("Could not keep the API key: {e}"),
            }
        }
        self.vtt_changed();
    }

    pub(crate) fn conn_opened(&mut self) {
        let all = self.vtt.connections();
        let kept = self
            .vtt
            .editing
            .as_ref()
            .is_some_and(|id| all.iter().any(|c| &c.id == id));
        if !kept {
            self.vtt.editing = all.first().map(|c| c.id.clone());
        }
        self.vtt.conn_note = if all.is_empty() {
            "No connection yet: add one.".into()
        } else {
            String::new()
        };
        self.fill_conn_fields();
    }

    pub(crate) fn conn_picked(&mut self, index: usize, form: &ConnForm) {
        self.conn_apply(form);
        self.vtt.editing = self.vtt.connections().into_iter().nth(index).map(|c| c.id);
        self.vtt.conn_note.clear();
        self.fill_conn_fields();
    }

    pub(crate) fn conn_add(&mut self, form: &ConnForm) {
        self.conn_apply(form);
        let Some(link) = self.vtt.links.first().cloned() else {
            return;
        };
        let id = self.vtt.new_id(link.id());
        let count = self
            .vtt
            .connections()
            .iter()
            .filter(|c| Arc::ptr_eq(&c.link, &link))
            .count();
        let name = match count {
            0 => link.name().to_string(),
            n => format!("{} {}", link.name(), n + 1),
        };
        self.vtt.set_option(&id, LINK, link.id().to_string());
        self.vtt.set_option(&id, NAME, name);
        self.vtt.editing = Some(id);
        self.vtt.conn_note =
            "Enter the relay's address and its API key, then check the connection.".into();
        self.fill_conn_fields();
    }

    /// *Remove*: the connection shown, with its key.
    pub(crate) fn conn_remove(&mut self) {
        let Some(id) = self.vtt.editing.take() else {
            return;
        };
        let Some(conn) = self.vtt.conn(&id) else {
            return;
        };
        let name = self.vtt.name(&conn);
        let removed = self.vtt.remove_connection(&id);
        self.vtt.editing = self.vtt.connections().first().map(|c| c.id.clone());
        // The send dialog's target may have moved.
        self.vtt.target = 0;
        self.events.push_back(Event::SendTargetReset);
        self.vtt.conn_note = match removed {
            Ok(()) => format!("“{name}” removed, with its API key."),
            Err(e) => format!("“{name}” removed; its API key could not be deleted: {e}"),
        };
        self.fill_conn_fields();
    }

    /// *Forget*: removes the shown connection's kept key.
    pub(crate) fn conn_forget_key(&mut self) {
        let Some(id) = self.vtt.editing.clone() else {
            return;
        };
        self.vtt.conn_note = match self.vtt.delete_key(&id) {
            Ok(()) => {
                if self.vtt.worlds_of.as_deref() == Some(id.as_str()) {
                    self.vtt.worlds_of = None;
                    self.vtt.worlds.clear();
                }
                "The API key was removed. Enter one to send again.".to_string()
            }
            Err(e) => format!("Could not remove the API key: {e}"),
        };
        self.fill_conn_fields();
    }

    /// *Check connection*: asks the relay for its worlds in the background.
    pub(crate) fn conn_check(&mut self, form: &ConnForm) {
        self.conn_apply(form);
        let Some(conn) = self.vtt.editing.clone().and_then(|id| self.vtt.conn(&id)) else {
            return;
        };
        // In this dialog: what to fill in, not where.
        let connection = match self.vtt.connection(&conn.id) {
            Ok(c) => c,
            Err(e) => {
                self.vtt.conn_note = if self.vtt.option(&conn.id, URL).is_empty() {
                    "Enter the relay's address first, e.g. http://host:3010".into()
                } else if self.vtt.key(&conn.id).is_none() {
                    "Enter the relay's API key first".into()
                } else {
                    capitalized(&e)
                };
                self.vtt_changed();
                return;
            }
        };
        self.vtt.conn_busy = true;
        self.vtt.conn_note = "Checking…".into();
        self.vtt_changed();
        self.spawn(move |report| {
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
            report.send(move |session| session.conn_probed(&conn.id, result, &sounds));
        });
    }

    /// A check's answer: shown if its connection is still the one shown;
    /// the worlds it found serve the send dialog too.
    fn conn_probed(
        &mut self,
        id: &str,
        result: Result<Vec<World>, LinkError>,
        sounds: &Result<(), String>,
    ) {
        self.vtt.conn_busy = false;
        if self.vtt.editing.as_deref() == Some(id) {
            let mut note = probe_note(&result);
            if result.is_ok() {
                note.push_str(&match sounds {
                    Ok(()) => " Door sound previews: available.".to_string(),
                    Err(e) => format!(" Door sound previews: not available ({e})."),
                });
            }
            self.vtt.conn_note = note;
        }
        if let Ok(worlds) = result {
            self.vtt.worlds = worlds;
            self.vtt.worlds_of = Some(id.to_string());
        }
        self.vtt_changed();
    }
}
