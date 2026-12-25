package app.mapsloth.bridge

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import uniffi.mapsloth_android.PrintView
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.PrintForm

/**
 * Print mode (ADR-0093): its settings and what the session makes of them.
 * [send] gives the session an intent.
 */
class Print(
    start: PrintForm,
    /** The poster sizes and the printer's papers to choose from (the last: custom). */
    val posters: List<String>,
    val papers: List<String>,
    private val send: (Intent) -> Unit,
) {
    /** The levels, the preview and what runs. */
    var view by mutableStateOf<PrintView?>(null)
        internal set

    /** The settings as chosen. */
    var form by mutableStateOf(start)
        private set

    fun enter() = send(Intent.EnterPrint(form))

    fun leave() = send(Intent.LeavePrint)

    /** Lays the print out again with [form]. */
    fun change(form: PrintForm) {
        this.form = form
        send(Intent.PrintChanged(form))
    }

    /** Moves a level on the joined poster: its corner to [x], [y] in mm. */
    fun move(level: ULong, x: Double, y: Double) = send(Intent.MovePrintLevel(level, x, y))

    /** Turns a level on the joined poster by 90°. */
    fun turn(level: ULong) = send(Intent.TurnPrintLevel(level))

    /** Arranges the levels automatically again. */
    fun arrange() = send(Intent.ArrangePrintLevels)

    /** Asks where the PDF goes, then writes it. */
    fun save() = send(Intent.SavePrint(form))
}
