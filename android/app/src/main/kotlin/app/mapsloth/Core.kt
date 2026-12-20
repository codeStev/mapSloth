package app.mapsloth

import android.content.Context
import android.os.Environment
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.File
import uniffi.mapsloth_android.Dirs
import uniffi.mapsloth_android.Listener
import uniffi.mapsloth_android.MapSloth
import uniffi.mapsloth_session.Answer
import uniffi.mapsloth_session.Event
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.PathRequest
import uniffi.mapsloth_session.Point
import uniffi.mapsloth_session.PointerInput
import uniffi.mapsloth_session.PointerKind
import uniffi.mapsloth_session.PointerPhase
import uniffi.mapsloth_session.ToolInfo

/** `Documents/MapSloth`, where maps and packs live (ADR-0097). */
fun documents(): File = File(
    Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOCUMENTS),
    "MapSloth",
).apply { mkdirs() }

/**
 * The Rust session (ADR-0098) and what the Compose UI shows of it. Intents
 * go in on the main thread; questions come back as events and wait in
 * [questions] until answered.
 */
class Core(
    context: Context,
    /** Where maps and packs live: [documents] (tests give their own). */
    val folder: File = documents(),
) {

    private val main = Handler(Looper.getMainLooper())

    /** Asks the map view to draw again (set by it). */
    var redraw: () -> Unit = {}

    var title by mutableStateOf("")
        private set
    var status by mutableStateOf("")
        private set

    /** The tools, in the rail's order. */
    var tools by mutableStateOf<List<ToolInfo>>(emptyList())
        private set

    /** The tool in use. */
    var activeTool by mutableStateOf<ToolInfo?>(null)
        private set

    /** Whether Undo and Redo can run (the command registry's say). */
    var canUndo by mutableStateOf(false)
        private set
    var canRedo by mutableStateOf(false)
        private set

    /** The on-screen modifier chips (ADR-0097): held for the tool. */
    var shift by mutableStateOf(false)
    var ctrl by mutableStateOf(false)

    /** Questions the session asked, oldest first. */
    val questions = mutableStateListOf<Event>()

    /** A map to open once the session asks which one. */
    private var opening: String? = null

    private val listener = object : Listener {
        override fun changed() {
            main.post { send(Intent.Poll) }
        }

        override fun imagesReady() {
            redraw()
        }
    }

    val session: MapSloth = run {
        val files = context.filesDir
        MapSloth(
            Dirs(
                data = files.path,
                config = File(files, "config").path,
                assets = File(files, "assets").path,
            ),
            listener,
        )
    }

    init {
        tools = session.tools()
        refresh()
    }

    /** Gives [intent] to the session and shows what follows. */
    fun send(intent: Intent): Boolean {
        val done = session.send(intent)
        for (event in done.events) handle(event)
        refresh()
        redraw()
        return done.handled
    }

    /**
     * A pointer on the map for the active tool, at ([x], [y]) logical
     * pixels in the map area, with the modifier chips held; a pen's
     * [pressure] and what the pointer is (ADR-0103).
     */
    fun pointer(phase: PointerPhase, x: Double, y: Double, pressure: Float?, kind: PointerKind) {
        send(Intent.Pointer(PointerInput(phase, Point(x, y), shift, ctrl, pressure, kind)))
    }

    /** Opens the map at [path] (asking about unsaved changes first). */
    fun open(path: String) {
        opening = path
        send(Intent.OpenMap)
    }

    /** Answers the oldest question with [answer]. */
    fun answer(answer: Answer) {
        questions.removeFirstOrNull()
        send(Intent.Answer(answer))
    }

    private fun handle(event: Event) {
        when {
            event is Event.AskPath && event.v1 is PathRequest.Open && opening != null -> {
                val path = opening
                opening = null
                send(Intent.Answer(Answer.Path(path)))
            }
            event is Event.AskPath && event.v1 is PathRequest.Save -> {
                val suggested = event.v1.suggested
                send(Intent.Answer(Answer.Path(File(folder, suggested).path)))
            }
            else -> questions.add(event)
        }
    }

    private fun refresh() {
        title = session.title()
        session.takeStatus()?.let { status = it }
        activeTool = session.activeTool()
        val commands = session.commands()
        canUndo = commands.any { it.id == "undo" && it.enabled }
        canRedo = commands.any { it.id == "redo" && it.enabled }
    }
}
