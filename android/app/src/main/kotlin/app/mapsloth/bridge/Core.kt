package app.mapsloth.bridge

import android.graphics.Bitmap
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import uniffi.mapsloth_android.ChecklistView
import uniffi.mapsloth_android.DarknessChoice
import uniffi.mapsloth_android.Dirs
import uniffi.mapsloth_android.FileView
import uniffi.mapsloth_android.Frame
import uniffi.mapsloth_android.GridChoice
import uniffi.mapsloth_android.LayerRole
import uniffi.mapsloth_android.LegendRow
import uniffi.mapsloth_android.LevelsView
import uniffi.mapsloth_android.LibraryView
import uniffi.mapsloth_android.Listener
import uniffi.mapsloth_android.MapInfo
import uniffi.mapsloth_android.MapSloth
import uniffi.mapsloth_android.StampsView
import uniffi.mapsloth_android.WallFindings
import uniffi.mapsloth_session.Answer
import uniffi.mapsloth_session.CollectionView
import uniffi.mapsloth_session.Command
import uniffi.mapsloth_session.Event
import uniffi.mapsloth_session.ImportView
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.MapCard
import uniffi.mapsloth_session.ModRow
import uniffi.mapsloth_session.NoteMark
import uniffi.mapsloth_session.PackView
import uniffi.mapsloth_session.PaletteRow
import uniffi.mapsloth_session.PathRequest
import uniffi.mapsloth_session.Pixels
import uniffi.mapsloth_session.Point
import uniffi.mapsloth_session.PointerInput
import uniffi.mapsloth_session.PointerKind
import uniffi.mapsloth_session.PointerPhase
import uniffi.mapsloth_session.PortalView
import uniffi.mapsloth_session.Shape
import uniffi.mapsloth_session.SnapMode
import uniffi.mapsloth_session.ToolInfo
import uniffi.mapsloth_session.ToolPanel
import uniffi.mapsloth_session.ToolWheel
import uniffi.mapsloth_session.ViewSwitches
import java.io.File
import java.util.concurrent.TimeUnit

/** A map file's extension. */
private const val MAP = "slothmap"

/** A map collection's file extension. */
private const val COLLECTION = "slothcollection"

/** The settings' key for the folded legend, the desktop's too. */
private const val LEGEND_FOLDED = "mapLegendFolded"

/**
 * The Rust session (ADR-0098) and what the Compose UI shows of it. Intents
 * go in on the main thread; questions come back as events and wait in
 * [questions] until answered.
 */
class Core(
    /** The app's own files: the settings and the asset index. */
    files: File,
    /** Where maps and packs live (ADR-0097). */
    val folder: File,
    private val ports: Ports,
) {

    private val main = Handler(Looper.getMainLooper())

    /** Asks the map view to draw again (set by it while it is there). */
    var redraw: (() -> Unit)? = null

    /** Runs a command the session leaves to the window (set by the map screen). */
    var window: (String) -> Unit = {}

    var title by mutableStateOf("")
        private set
    var status by mutableStateOf("")
        private set

    /** The open map's file; `null` if it was never saved. */
    var openPath by mutableStateOf<String?>(null)
        private set

    /** The tools, in the rail's order. */
    var tools by mutableStateOf<List<ToolInfo>>(emptyList())
        private set

    /** The tool wheel while it is open (ADR-0105). */
    var toolWheel by mutableStateOf<ToolWheel?>(null)
        private set

    /** The active tool is drawing something: Done, Undo point, Cancel show. */
    var drafting by mutableStateOf(false)
        private set

    /** The tool in use. */
    var activeTool by mutableStateOf<ToolInfo?>(null)
        private set

    /**
     * What the map shows over the art: the selection's outline, guides
     * and the active tool's overlay (screen pixels; hover too). Wall
     * check's marks come with its switch.
     */
    var overlay by mutableStateOf<List<Shape>>(emptyList())
        private set

    /** The portals on the map (screen pixels) and the selected one's link. */
    var portals by mutableStateOf<PortalView?>(null)
        private set

    /** The notes' markers on the map (screen pixels). */
    var notes by mutableStateOf<List<NoteMark>>(emptyList())
        private set

    /** The palette's swatches (the session's, the desktop's too). */
    val palette: List<String> by lazy { session.palette() }

    /** The colour marked in the palette: new objects', or that of what the tool colours. */
    var color by mutableStateOf<uniffi.mapsloth_session.SelectionColor>(
        uniffi.mapsloth_session.SelectionColor.Nothing,
    )
        private set

    /** What picking a colour does now. */
    var paletteHint by mutableStateOf("")
        private set

    /** The selected objects' colour (the inspector's Colour row). */
    var selectionColor by mutableStateOf<uniffi.mapsloth_session.SelectionColor>(
        uniffi.mapsloth_session.SelectionColor.Nothing,
    )
        private set

    /** The panel shown: the active tool's settings, or the inspector. */
    var panel by mutableStateOf<ToolPanel?>(null)
        private set

    /** Whether Undo and Redo can run (the command registry's say). */
    var canUndo by mutableStateOf(false)
        private set
    var canRedo by mutableStateOf(false)
        private set

    /** The command registry: what the menus offer. */
    var commands by mutableStateOf<List<Command>>(emptyList())
        private set

    /** What the command palette found. */
    var found by mutableStateOf<List<PaletteRow>>(emptyList())
        private set

    /** The session's palette revision shown. */
    private var foundShown: ULong? = null

    /** The ids of the commands that can run now (the registry's). */
    var enabled by mutableStateOf<Set<String>>(emptySet())
        private set

    /** Something is selected. */
    val selected: Boolean get() = "delete" in enabled

    /** The levels and the current level's layers. */
    var levels by mutableStateOf<LevelsView?>(null)
        private set

    /** The pack builder is open (ADR-0131). */
    var buildingPack by mutableStateOf(false)

    /** The pack in it, as last shown. */
    var pack by mutableStateOf<PackView?>(null)
        private set

    /** The first image picked in it. */
    var packPicture by mutableStateOf<Pixels?>(null)
        private set

    /** The mod manager is open (ADR-0134). */
    var showingMods by mutableStateOf(false)

    /** What runs in the background and how it went. */
    val activities = Activities(ports.outputs.work) { send(it) }

    /** The installed mods. */
    var mods by mutableStateOf<List<ModRow>>(emptyList())
        private set

    /** The session's mods revision shown. */
    private var modsShown: ULong? = null

    /** The open map collection (ADR-0119). */
    var collection by mutableStateOf<CollectionView?>(null)
        private set

    /** The roles a layer can have, in their menu's order. */
    val layerRoles: List<LayerRole> by lazy { session.layerRoles() }

    /** Grid snapping (the map corner's switch: no Ctrl key on a tablet). */
    var snapMode by mutableStateOf(SnapMode.CELLS)
        private set

    /** Switches grid snapping to the next mode (off, cells, half, centers). */
    fun nextSnap() {
        snapMode = SnapMode.entries[(snapMode.ordinal + 1) % SnapMode.entries.size]
        session.setSnapMode(snapMode)
    }

    /** What the map shows, and snapping to objects. */
    var switches by mutableStateOf(ViewSwitches(false, false, false, false, false, false, false))
        private set

    /** Shows [switches] from now on. */
    fun show(switches: ViewSwitches) {
        session.setSwitches(switches)
        refresh()
        redraw?.invoke()
    }

    /** The map's size, grid and darkness, and what can be chosen. */
    var mapInfo by mutableStateOf<MapInfo?>(null)
        private set
    val grids: List<GridChoice> by lazy { session.gridChoices() }
    val darknesses: List<DarknessChoice> by lazy { session.darknessChoices() }

    /** "Ready for the VTT?", as `Intent.Check` left it. */
    var checklist by mutableStateOf<ChecklistView?>(null)
        private set

    /** Wall check's findings (`null`: none, or switched off). */
    var walls by mutableStateOf<WallFindings?>(null)
        private set

    /** The legend's lines (none: switched off, or nothing marked). */
    var legend by mutableStateOf<List<LegendRow>>(emptyList())
        private set

    /** The library sheet is open (its state is fetched only then). */
    var libraryOpen by mutableStateOf(false)

    /** The panel slot the library picks an asset for (`null`: the tool in use takes it). */
    var slot by mutableStateOf<PanelSlot?>(null)

    /** The library as the session narrowed it, while the sheet is open. */
    var library by mutableStateOf<LibraryView?>(null)
        private set

    /** The import running, or how the last one went until it was seen. */
    var importing by mutableStateOf<ImportView?>(null)
        private set

    /** The finished import whose result was seen. */
    private var importSeen: ImportView? = null

    /** The library was closed: a result it showed doesn't show again. */
    fun importSeen() {
        if (importing?.running == false) {
            importSeen = importing
            importing = null
        }
    }

    /** Whose file the inspector shows, and where it is (`null`: nobody's). */
    var file by mutableStateOf<FileView?>(null)
        private set

    /** Where a mouse or pen is over the map, in logical pixels (`null`: away, or a finger). */
    var hovered: Point? = null

    /** The stamps, while the sheet is open. */
    var stamps by mutableStateOf<StampsView?>(null)
        private set

    /** Counts up when decoded thumbnails arrived: the sheet asks again. */
    var thumbnails by mutableIntStateOf(0)
        private set

    /** Questions the session asked, oldest first. */
    val questions = mutableStateListOf<Event>()

    /** A map to open once the session asks which one. */
    private var opening: String? = null

    /** Where a file with [extension] is saved: maps and collections in the shared folder, packs in one in there. */
    fun saveFolder(extension: String): File = when {
        extension == MAP || extension == COLLECTION -> folder
        Sought.PACKS.takes(".$extension") -> File(folder, "Packs").apply { mkdirs() }
        // Prints.
        else -> exports.folder
    }

    /** An export is running. */
    var exporting by mutableStateOf(false)
        private set

    private val listener = object : Listener {
        override fun changed() {
            main.post { send(Intent.Poll) }
        }

        override fun imagesReady() {
            redraw?.invoke()
            main.post { thumbnails++ }
        }
    }

    /** Asset packs on network shares (ADR-0117). */
    val shares: NetworkShares =
        NetworkShares(ports.shares, ports.vault, { packs.import(it) }, foundMods = { modPicker.fetch(it) }) {
            main.post { status = it }
        }

    private val packFiles = AllPackFiles(shares, ports.files)

    private val session: MapSloth = run {
        MapSloth(
            Dirs(
                data = files.path,
                config = File(files, "config").path,
                assets = File(files, "assets").path,
                themes = File(folder, "Themes").path,
                mods = File(folder, "Mods").path,
            ),
            listener,
            SystemDevice(ports.vault, ports.roots, packFiles),
        )
    }

    /** Exporting to files. */
    val exports = Exports(session, folder) { send(it) }

    /** Sending to a running VTT. */
    val vtt = Vtt({ send(it) }) { session.sendSummary(it.toUInt(), exports.ppc) }

    /** Which packs an import takes. */
    val packs: PackPicker = PackPicker(folder, packFiles) { send(Intent.ImportPacks) }

    /** Mods to install from elsewhere than the shared folder. */
    val modPicker: ModPicker =
        ModPicker(packFiles, File(files, "picked-mods"), { send(Intent.InstallMod) }) { status = it }

    /** The folder in the shared one that installed mods are copied to. */
    val modsFolder: File = File(session.modsFolder())

    private val sounds =
        DoorSounds({ session.doorSound(it) }, ports.outputs.sounds, say = { main.post { status = it } })

    /** Print mode. */
    val print = Print(
        session.printForm(),
        session.printPosters(),
        session.printPapers(),
        File(files, "print")
    ) { send(it) }

    /** The session's print revision shown. */
    private var printShown: ULong? = null

    /** The session's VTT revision shown. */
    private var vttShown: ULong? = null

    /** Counts up when a map was opened by answering a question (a restore). */
    var opened by mutableIntStateOf(0)
        private set

    private val autosaveMillis = TimeUnit.SECONDS.toMillis(session.autosaveSeconds().toLong())

    /** Autosave (ADR-0029): unsaved changes go to recovery copies regularly. */
    private val autosave: Runnable = object : Runnable {
        override fun run() {
            send(Intent.AutosaveTick)
            main.postDelayed(this, autosaveMillis)
        }
    }

    /** How the library shows what it has. */
    val shelf = Shelf(session)

    private var folded by mutableStateOf(session.layoutValue(LEGEND_FOLDED) == "true")

    /** The legend is folded to its heading. */
    var legendFolded: Boolean
        get() = folded
        set(value) {
            folded = value
            session.setLayoutValue(LEGEND_FOLDED, value.toString())
        }

    /** Other builds of the app, to install (ADR-0115). */
    val builds = Builds(ports.builds)

    /** The app's theme. */
    val look = Look(session, redraw = { redraw?.invoke() }, chosen = { refresh() })

    /** What a finger on the map does. */
    val touch = Touch(session)

    init {
        snapMode = session.snapMode()
        refresh()
        main.postDelayed(autosave, autosaveMillis)
        // Copies an earlier run left behind (it ended without saving).
        send(Intent.OfferRecoveries)
    }

    /**
     * Gives [intent] to the session and shows what follows. A [light]
     * update (a pen moving) skips the panel and the commands, which only
     * change once it's lifted.
     */
    fun send(intent: Intent, light: Boolean = false): Boolean {
        val done = session.send(intent)
        for (event in done.events) handle(event)
        refresh(light)
        redraw?.invoke()
        return done.handled
    }

    /** Where the map area was last placed (left, width, height). */
    private var mapArea: Triple<Double, Double, Double>? = null

    /**
     * The map area is [width] × [height] logical pixels now, [left] from
     * the window's edge (a panel or the inspector came or went): the map
     * stays where it is on screen, and the overlay follows at once.
     */
    fun placed(left: Double, width: Double, height: Double) {
        val area = Triple(left, width, height)
        if (area == mapArea) return
        mapArea = area
        session.place(left, width, height)
        overlay = session.overlay()
        portals = session.portals()
        notes = session.notes()
        redraw?.invoke()
    }

    /** A pointer on the map for the active tool (ADR-0103). */
    fun pointer(input: PointerInput) {
        hovered = input.screen.takeIf { input.kind != PointerKind.TOUCH }
        val moving = input.phase == PointerPhase.DRAG || input.phase == PointerPhase.HOVER
        val shift = input.shift || touch.other
        send(Intent.Pointer(input.copy(shift = shift)), light = moving)
    }

    /** Opens the map at [path] (asking about unsaved changes first). */
    fun open(path: String) {
        opening = path
        send(Intent.OpenMap)
    }

    /** Sends the map as the send dialog says. */
    fun sendToVtt() {
        send(Intent.VttSend(vtt.form.copy(ppc = exports.ppc)))
    }

    /** Sends the map again where it went last, or opens the dialog. */
    fun updateInVtt() {
        send(Intent.VttQuickSend(exports.ppc))
    }

    /** Hands [pdf] to a printer. */
    fun print(pdf: File) = ports.outputs.printer.print(pdf, null)

    /** Hands [files] to other apps. */
    fun share(files: List<File>) = ports.outputs.sharer.share(files)

    /** Answers the oldest question with [answer]. */
    fun answer(answer: Answer) {
        val question = questions.removeFirstOrNull()
        send(Intent.Answer(answer))
        // A restored copy is the open map now: show it.
        if (question is Event.AskRestore && answer == Answer.Restore(true)) opened++
    }

    /** The maps in the shared folder (reads files: not on the main thread). */
    fun mapCards(): List<MapCard> = session.mapCards(folder.path)

    /**
     * The files with [extension] in the shared folder and its folders, the
     * exports and the installed mods left out (reads files: not on the main thread).
     */
    fun files(extension: String): List<File> = folder.walkTopDown()
        .onEnter { it != exports.folder && it != modsFolder }
        .filter { it.isFile && it.extension == extension }.sortedBy { it.path }.toList()

    private val pictures = MapPictures(File(files, "map-pictures")) { session.mapPicture(it) }

    /** The picture of [card]'s map (may draw it: not on the main thread). */
    fun mapPicture(card: MapCard): Bitmap? = pictures.of(card)

    /** The asset's thumbnail, once decoded. */
    fun thumbnail(hash: String): Pixels? = session.thumbnail(hash)

    /** The stamp's thumbnail (bakes it: not on the main thread). */
    fun stampThumbnail(key: String): Pixels? = session.stampThumbnail(key)

    /** The folders with images in the shared folder, the exports left out (reads files: not on the main thread). */
    fun imageFolders(): List<File> = imageFolders(folder, exports.folder)

    /** The images in the shared folder, the exports left out (reads files: not on the main thread). */
    fun images(): List<File> = images(folder, exports.folder)

    /** Where grid point ([x], [y]) is on the map view, in logical pixels. */
    fun screenPoint(x: Double, y: Double): Point = session.screenPoint(x, y)

    /** Stores the settings (the app goes to the background). */
    fun saveSettings() = session.saveSettings()

    /** The map view has a new GL context: the renderer sets itself up again. */
    fun glLost() = session.glLost()

    /** The map view is [width] × [height] logical pixels now. */
    fun resized(width: Double, height: Double) = session.resize(width, height)

    /** Draws the map (on the GL thread); whether it needs another frame. */
    fun draw(frame: Frame): Boolean = session.draw(frame)

    private fun handle(event: Event) {
        when {
            event is Event.AskPath && event.v1 is PathRequest.Open && opening != null -> {
                val path = opening
                opening = null
                send(Intent.Answer(Answer.Path(path)))
            }
            event is Event.AskPath && event.v1 is PathRequest.Export ->
                send(Intent.Answer(Answer.Path(exports.path(event.v1))))
            event is Event.AskPacks -> {
                send(Intent.Answer(Answer.Paths(packs.answer(event.filter.extensions))))
                // The desktop asks with a file dialog; here nothing to
                // import would otherwise do nothing visible.
                packs.note?.let { status = it }
            }
            event is Event.AskMods && modPicker.answer() != null ->
                send(Intent.Answer(Answer.Paths(modPicker.answer().orEmpty())))
            // Assets may have become known: ask for their thumbnails again.
            event is Event.LibraryImported -> {
                pictures.clear()
                thumbnails++
            }
            event is Event.ShowStamps -> shelf.stampsTab = event.v1
            event is Event.WindowCommand -> window(event.v1)
            event is Event.PreviewSound -> sounds.preview(event.v1)
            event is Event.PrintReady -> ports.outputs.printer.print(File(event.v1.file), event.v1.printPaper())
            vtt.handle(event) -> {}
            else -> questions.add(event)
        }
    }

    private fun refresh(light: Boolean = false) {
        refreshMap()
        session.takeStatus()?.let { status = it }
        overlay = session.overlay()
        portals = session.portals()
        notes = session.notes()
        toolWheel = session.toolWheel()
        if (light) return
        val import = session.importView()
        // The next import may end the same way.
        if (import?.running == true) importSeen = null
        importing = import?.takeIf { it != importSeen }
        if (libraryOpen) {
            library = session.library()
            stamps = session.stamps()
        }
        levels = session.levels()
        collection = session.collection()
        if (buildingPack) {
            pack = session.pack()
            packPicture = session.packPicture()
        }
        exporting = session.exporting()
        switches = session.switches()
        mapInfo = session.mapInfo()
        checklist = session.checklist()
        walls = session.wallFindings()
        legend = session.legend()
        val prints = session.printRevision()
        if (prints != printShown) {
            printShown = prints
            print.view = session.printView()
        }
        val sends = session.vttRevision()
        if (sends != vttShown) {
            vttShown = sends
            vtt.view = session.vttView()
            vtt.connections = session.connView()
        }
        refreshMods()
        activities.refresh(session)
        val tool = session.activeTool()
        if (tool?.id != activeTool?.id) touch.other = false
        activeTool = tool
        drafting = session.drafting()
        panel = session.panel()
        file = session.fileView()
        color = session.paletteColor()
        paletteHint = session.paletteHint()
        selectionColor = session.selectionColor()
        val finds = session.paletteRevision()
        if (finds != foundShown) {
            foundShown = finds
            found = session.paletteRows()
        }
        commands = session.commands()
        enabled = commands.filter { it.enabled }.map { it.id }.toSet()
        canUndo = "undo" in enabled
        canRedo = "redo" in enabled
    }

    /** Which map is open. */
    private fun refreshMap() {
        title = session.title()
        openPath = session.openPath()
    }

    /** The mods and the tools they add, when they changed. */
    private fun refreshMods() {
        val revision = session.modsRevision()
        if (revision == modsShown) return
        modsShown = revision
        mods = session.mods()
        tools = session.tools()
    }
}
