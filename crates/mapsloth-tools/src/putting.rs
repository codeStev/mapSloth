//! What the tools that put something down with a click (Place, Stamp)
//! share: the click itself and turning what is put down.

use mapsloth_plugin_api::{Click, Modifiers, PointerEvent, PointerPhase};

/// Follows a press in `click`; whether `event` ends one that didn't become
/// a drag.
pub fn clicked(click: &mut Option<Click>, event: &PointerEvent) -> bool {
    match event.phase {
        PointerPhase::Press => *click = Some(Click::press(event.screen)),
        PointerPhase::Drag => {
            if let Some(click) = click {
                click.moved(event.screen);
            }
        }
        PointerPhase::Release => return click.take().is_some_and(|c| !c.dragged()),
        PointerPhase::Hover => {}
    }
    false
}

/// How far (degrees) the wheel turns what is put down: by quarters with
/// Shift, freely with Alt; else the wheel isn't for the tool.
pub fn wheel_turn(delta: f64, modifiers: Modifiers) -> Option<f64> {
    if modifiers.shift {
        Some(if delta > 0.0 { 90.0 } else { -90.0 })
    } else if modifiers.alt {
        Some(delta / 24.0)
    } else {
        None
    }
}

/// `rotation` turned by `degrees`, landing exactly on whole degrees after
/// many small turns.
pub fn turned(rotation: f64, degrees: f64) -> f64 {
    let turned = (rotation + degrees).rem_euclid(360.0);
    if (turned - turned.round()).abs() < 1e-6 {
        turned.round() % 360.0
    } else {
        turned
    }
}
