package app.mapsloth.bridge

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import uniffi.mapsloth_android.MapSloth

/** Where the settings' layout keeps [Touch.penOnly]. */
private const val PEN_ONLY = "penOnly"

/** What a finger on the map does (ADR-0139). */
class Touch internal constructor(private val session: MapSloth) {
    /** Only the pen uses the tools; a finger always moves the map. The user's choice, kept with the settings. */
    var penOnly by mutableStateOf(session.layoutValue(PEN_ONLY) == true.toString())
        private set

    /** What the tool's `touch_switch` names is on: the other mode a finger can't hold a button for. */
    var other by mutableStateOf(false)
        internal set

    /** Whether only the pen draws from now on. */
    fun drawWithPenOnly(only: Boolean) {
        penOnly = only
        session.setLayoutValue(PEN_ONLY, only.toString())
    }

    /** Switches the tool's other mode on or off; another tool starts without it. */
    fun switchOther() {
        other = !other
    }
}
