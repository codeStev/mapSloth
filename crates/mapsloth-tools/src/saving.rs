//! Saving the selection as a stamp (ADR-0090, ADR-0139): shared by the
//! Select tool's inspector and the Stamp tool's panel.

use mapsloth_application::{ports::PrefabStore, prefabs};
use mapsloth_domain::{id::LightId, scene::Scene};
use mapsloth_plugin_api::{PanelEvent, ToolContext, Widget};

/// The name field and the button.
const NAME: &str = "stamp-name";
const SAVE: &str = "stamp-save";

/// The section that saves the selection: the name typed so far.
#[derive(Debug, Default)]
pub struct StampForm {
    name: String,
}

impl StampForm {
    /// Its widgets, ending with `hint`.
    pub fn widgets(&self, hint: &str) -> Vec<Widget> {
        vec![
            Widget::Caption("Save as a stamp".into()),
            Widget::TextField {
                id: NAME.into(),
                label: String::new(),
                value: self.name.clone(),
                placeholder: "Stamp name".into(),
                multiline: false,
            },
            Widget::Button {
                id: SAVE.into(),
                label: "Save the selection as a stamp".into(),
                enabled: true,
            },
            Widget::Hint(hint.into()),
        ]
    }

    /// Takes over what is typed; whether `event` asks to save.
    pub fn event(&mut self, event: &PanelEvent) -> bool {
        match event {
            // Only the button saves: a field is also done when it loses
            // the focus, e.g. to that button.
            PanelEvent::Text { id, text } | PanelEvent::TextDone { id, text } if id == NAME => {
                self.name = text.clone();
                false
            }
            PanelEvent::Button { id } => id == SAVE,
            _ => false,
        }
    }

    /// Saves the selected objects (and a selected light) in `store`: the
    /// stamp's key and the stamp, or `None` after saying why not.
    pub fn save(
        &mut self,
        cx: &mut ToolContext,
        store: &dyn PrefabStore,
    ) -> Option<(String, Scene)> {
        let name = self.name.trim();
        let name = if name.is_empty() { "Stamp" } else { name };
        // Only a light the user selected comes along, never ones lying nearby.
        let lights: Vec<LightId> = cx.selection.light().into_iter().collect();
        let Some(prefab) = prefabs::capture(cx.editor.scene(), cx.selection, &lights, name, cx.ids)
        else {
            cx.say("Select the objects for the stamp first");
            return None;
        };
        match store.save(&prefab) {
            Ok(key) => {
                self.name.clear();
                Some((key, prefab))
            }
            Err(e) => {
                cx.say(format!("Could not save the stamp: {e}"));
                None
            }
        }
    }
}
