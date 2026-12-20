// A Kotlin UI as UniFFI names the session: sends Open and Pick, reads
// `shown`, never sends Undo nor reads `label` (only a local `labelText`).
package fixture

import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Row

fun screen(send: (Intent) -> Unit, row: Row) {
    send(Intent.Open("map"))
    send(Intent.Pick(index = 2u))
    if (row.shown) {
        val labelText = "x"
    }
}
