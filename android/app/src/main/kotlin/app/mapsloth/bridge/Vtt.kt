package app.mapsloth.bridge

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import uniffi.mapsloth_android.SendSummary
import uniffi.mapsloth_session.ConnForm
import uniffi.mapsloth_session.ConnView
import uniffi.mapsloth_session.Event
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.SendForm
import uniffi.mapsloth_session.VttView

/**
 * *Send to Foundry VTT* and *VTT connections* (ADR-0073, ADR-0077): what
 * their dialogs show and hold. The session decides and runs the requests;
 * [send] gives it an intent, [summarize] says what sending to a target
 * takes along.
 */
class Vtt(
    private val send: (Intent) -> Unit,
    private val summarize: (Int) -> SendSummary?,
) {
    /** The send dialog's lists and notes. */
    var view by mutableStateOf<VttView?>(null)
        internal set

    /** *VTT connections*' lists and notes. */
    var connections by mutableStateOf<ConnView?>(null)
        internal set

    /** The send dialog's fields. */
    var form by mutableStateOf(SendForm("", navigation = true, activate = false, startView = false, ppc = 0u))

    /** The fields of the connection shown (a typed key only until it's kept). */
    var connection by mutableStateOf(ConnForm("", "", "", smaller = false))

    /** Where the send dialog sends: 0 is a file, then the connections. */
    var target = 0
        private set

    /** The send dialog is open. */
    var sending by mutableStateOf(false)
        private set

    /** *VTT connections* is open (over the send dialog, if that is). */
    var connecting by mutableStateOf(false)
        private set

    /** The new folder's name while one is being added. */
    var folder by mutableStateOf<String?>(null)

    /** Opens the send dialog, or the connections if there is none yet. */
    fun openSend(wanted: Int = 1) {
        if ((view?.targets?.size ?: 0) <= 1) return openConnections()
        sending = true
        folder = null
        target = wanted
        send(Intent.VttOpened(wanted.toULong()))
        send(Intent.VttTargetChanged(wanted.toULong()))
    }

    /** What sending takes along (`null`: nowhere to send to). */
    fun summary(): SendSummary? = summarize(target)

    /** Sends to connection [wanted] instead. */
    fun aim(wanted: Int) {
        target = wanted
        send(Intent.VttTargetChanged(wanted.toULong()))
    }

    fun closeSend() {
        sending = false
    }

    fun openConnections() {
        connecting = true
        send(Intent.ConnOpened)
    }

    /** Keeps what was typed; the send dialog below lists what there is now. */
    fun closeConnections() {
        send(Intent.ConnApply(connection))
        connecting = false
        connection = connection.copy(key = "")
        if (!sending) return
        val last = (view?.targets?.size ?: 0) - 1
        if (last < 1) closeSend() else aim(target.coerceIn(1, last))
    }

    /** Shows what [event] says; `false` if it isn't about a VTT. */
    internal fun handle(event: Event): Boolean {
        when (event) {
            is Event.FillSendFields -> form = form.copy(
                sceneName = event.sceneName,
                navigation = event.navigation,
                activate = event.activate,
                startView = event.startView,
            )
            is Event.FillConnFields -> connection = ConnForm(event.name, event.url, "", event.smaller)
            is Event.ConnKeyTaken -> connection = connection.copy(key = "")
            is Event.FolderCreated -> folder = null
            is Event.CloseSendDialog -> closeSend()
            is Event.SendTargetReset -> target = 0
            is Event.OpenVttConnections -> openConnections()
            is Event.OpenSendDialog -> openSend(event.v1.toInt())
            else -> return false
        }
        return true
    }
}
