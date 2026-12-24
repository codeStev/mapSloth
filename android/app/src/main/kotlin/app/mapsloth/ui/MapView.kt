package app.mapsloth.ui

import android.opengl.GLSurfaceView
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerButtons
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.PointerIcon
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerKeyboardModifiers
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.isAltPressed
import androidx.compose.ui.input.pointer.isCtrlPressed
import androidx.compose.ui.input.pointer.isPrimaryPressed
import androidx.compose.ui.input.pointer.isShiftPressed
import androidx.compose.ui.input.pointer.pointerHoverIcon
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.viewinterop.AndroidView
import app.mapsloth.bridge.Core
import uniffi.mapsloth_android.Frame
import uniffi.mapsloth_session.Cursor
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Modifiers
import uniffi.mapsloth_session.Point
import uniffi.mapsloth_session.PointerInput
import uniffi.mapsloth_session.PointerKind
import uniffi.mapsloth_session.PointerPhase
import uniffi.mapsloth_session.ToolInfo
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10
import kotlin.math.exp

/** Whether a pen has been used: from then on fingers only move the view. */
private class Palm {
    var penSeen = false
}

/**
 * The map: drawn by the Rust renderer into a GLES 3 surface (ADR-0097).
 *
 * Input (ADR-0103's palm rejection):
 * - a pen draws with the active tool, its hover shows where;
 * - one finger draws too until a pen has been used, but only once it
 *   moves past the touch slop or lifts, so a second finger arriving first
 *   turns the touch into moving the view;
 * - two fingers (or one, once a pen was used) move and zoom the view;
 * - the S Pen's side button opens the tool wheel while the pen hovers
 *   (ADR-0105), and is the tools' other mode while it draws;
 * - a mouse draws, its other buttons move the view, its wheel zooms.
 */
@Composable
fun MapView(core: Core, modifier: Modifier = Modifier) {
    val density = LocalDensity.current.density.toDouble()
    val slop = LocalViewConfiguration.current.touchSlop
    val palm = remember { Palm() }
    val focus = LocalFocusManager.current
    val held = LocalWindowInfo.current
    DisposableEffect(core) {
        onDispose { core.redraw = {} }
    }
    // A pointer for the tool: where, and for a pen its pressure and end.
    fun tool(phase: PointerPhase, change: PointerInputChange, at: Offset = change.position, button: Boolean = false) =
        core.pointer(input(phase, change, Point(at.x / density, at.y / density), button, held.keyboardModifiers))
    Box(
        modifier
            .testTag("map")
            .pointerHoverIcon(pointer(core.activeTool))
            .onGloballyPositioned {
                val left = it.positionInWindow().x / density
                core.placed(left, it.size.width / density, it.size.height / density)
            }
            .pointerInput(core) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    // A field being typed in is done.
                    focus.clearFocus()
                    // The open tool wheel is for a tap of anything.
                    if (core.toolWheel != null) return@awaitEachGesture stroke(down, ::tool)
                    gesture(down, palm, slop, ::tool) { moveView(core, density) }
                }
            }
            .pointerInput(core) {
                // A pen or mouse hovering: the tool shows where it would draw.
                awaitPointerEventScope {
                    val pen = PenButton()
                    while (true) {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull() ?: continue
                        val hovers = change.type == PointerType.Stylus || change.type == PointerType.Mouse
                        if (pen.clicked(event, change)) {
                            val at = Point(change.position.x / density, change.position.y / density)
                            core.send(Intent.ToggleToolWheel(at))
                        } else if (event.type == PointerEventType.Move && !change.pressed && hovers) {
                            tool(PointerPhase.HOVER, change, change.position, event.buttons.heldOn(change))
                        } else if (event.type == PointerEventType.Exit) {
                            core.hovered = null
                        } else if (event.type == PointerEventType.Scroll) {
                            wheel(core, change, density, held.keyboardModifiers)
                        }
                    }
                }
            },
    ) {
        AndroidView(factory = { context ->
            GLSurfaceView(context).apply {
                setEGLContextClientVersion(3)
                preserveEGLContextOnPause = true
                setRenderer(Renderer(core, density) { requestRender() })
                renderMode = GLSurfaceView.RENDERMODE_WHEN_DIRTY
                core.redraw = { requestRender() }
            }
        })
    }
}

/**
 * The tool gets a pointer: its phase, the change, where (if not its own)
 * and whether the S Pen's side button is held (the other mode).
 */
private typealias ToTool = (PointerPhase, PointerInputChange, Offset, Boolean) -> Unit

/** What the session hears of a pointer at [place]. */
private fun input(
    phase: PointerPhase,
    change: PointerInputChange,
    place: Point,
    button: Boolean,
    keys: PointerKeyboardModifiers,
): PointerInput {
    val (pressure, kind) = when (change.type) {
        PointerType.Stylus -> change.pressure to PointerKind.PEN
        PointerType.Eraser -> change.pressure to PointerKind.ERASER
        PointerType.Mouse -> null to PointerKind.MOUSE
        else -> null to PointerKind.TOUCH
    }
    // The pen's side button is Shift (the other mode), like an attached
    // keyboard's; Ctrl only comes from there: snapping is the map corner's
    // switch.
    return PointerInput(phase, place, button || keys.isShiftPressed, keys.isCtrlPressed, pressure, kind)
}

/** What went [down] on the map: a stroke of the tool, or moving the view. */
private suspend fun AwaitPointerEventScope.gesture(
    down: PointerInputChange,
    palm: Palm,
    slop: Float,
    tool: ToTool,
    moveView: suspend AwaitPointerEventScope.() -> Unit,
) {
    val pen = down.type == PointerType.Stylus || down.type == PointerType.Eraser
    if (pen) palm.penSeen = true
    when {
        pen -> stroke(down, tool)
        // A mouse draws; its other buttons move the view.
        down.type == PointerType.Mouse ->
            if (currentEvent.buttons.isPrimaryPressed) stroke(down, tool) else moveView()
        palm.penSeen -> moveView()
        else -> fingerFirst(down, slop, tool, moveView)
    }
}

/** Tells a click of the S Pen's side button while it hovers. */
private class PenButton {
    private var held = false

    /** Whether [event] is the click: the button went down, the pen not on the glass. */
    fun clicked(event: PointerEvent, change: PointerInputChange): Boolean {
        val down = event.buttons.heldOn(change)
        val clicked = down && !held && !change.pressed
        held = down
        return clicked
    }
}

/**
 * Whether these buttons are the side button of the pen [change] is from.
 * Compose counts `BUTTON_STYLUS_PRIMARY` as the primary button, which for
 * a mouse is the one that draws.
 */
private fun PointerButtons.heldOn(change: PointerInputChange): Boolean =
    change.type == PointerType.Stylus && isPrimaryPressed

/**
 * A tool stroke: pressed where [down] went down (dragged on to [moved] if
 * it already moved), dragging until it lifts.
 */
private suspend fun AwaitPointerEventScope.stroke(
    down: PointerInputChange,
    tool: ToTool,
    moved: PointerInputChange? = null,
) {
    val button = currentEvent.buttons.heldOn(down)
    tool(PointerPhase.PRESS, down, down.position, button)
    var last = moved ?: down
    if (moved != null) tool(PointerPhase.DRAG, moved, moved.position, button)
    while (last.pressed) {
        last = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
        last.consume()
        if (last.pressed) tool(PointerPhase.DRAG, last, last.position, button)
    }
    tool(PointerPhase.RELEASE, last, last.position, button)
}

/**
 * One finger, no pen yet: a tap or a drag past [slop] goes to the tool; a
 * second finger first makes it [moveView].
 */
private suspend fun AwaitPointerEventScope.fingerFirst(
    down: PointerInputChange,
    slop: Float,
    tool: ToTool,
    moveView: suspend AwaitPointerEventScope.() -> Unit,
) {
    while (true) {
        val event = awaitPointerEvent()
        if (event.changes.count { it.pressed } > 1) return moveView()
        val change = event.changes.firstOrNull { it.id == down.id } ?: return
        if (!change.pressed) {
            tool(PointerPhase.PRESS, down, down.position, false)
            tool(PointerPhase.RELEASE, change, change.position, false)
            return
        }
        if ((change.position - down.position).getDistance() > slop) {
            return stroke(down, tool, moved = change)
        }
    }
}

/** The mouse's look over the map: what the active [tool] asks for. */
private fun pointer(tool: ToolInfo?): PointerIcon = when (tool?.cursor) {
    Cursor.CROSSHAIR -> PointerIcon.Crosshair
    Cursor.GRAB -> PointerIcon.Hand
    Cursor.DEFAULT, null -> PointerIcon.Default
}

/** A notch of the mouse wheel in the desktop's units, and its zoom per unit. */
private const val NOTCH = 60.0
private const val WHEEL_ZOOM = 0.0015

/**
 * The mouse wheel: with Shift or Alt for the tool (it turns what is put
 * down), else it zooms at the pointer.
 */
private fun wheel(core: Core, change: PointerInputChange, density: Double, keys: PointerKeyboardModifiers) {
    val by = change.scrollDelta
    // Shift + wheel may arrive as horizontal scrolling. Up is positive.
    val delta = -(if (by.y != 0f) by.y else by.x) * NOTCH
    val modifiers = Modifiers(shift = keys.isShiftPressed, ctrl = false, alt = keys.isAltPressed)
    if (!core.send(Intent.ToolWheel(delta, modifiers))) {
        val at = Point(change.position.x / density, change.position.y / density)
        core.send(Intent.Zoom(at, exp(delta * WHEEL_ZOOM)))
    }
    change.consume()
}

/** Moves and zooms the view with the fingers down, until all lift. */
private suspend fun AwaitPointerEventScope.moveView(core: Core, density: Double) {
    // An open edit is finished first, as on the desktop.
    core.send(Intent.Settle)
    while (true) {
        val event = awaitPointerEvent()
        if (event.changes.none { it.pressed }) return
        val pan = event.calculatePan()
        val zoom = event.calculateZoom()
        val centroid = event.calculateCentroid()
        if (pan != Offset.Zero) core.send(Intent.Pan(Point(pan.x / density, pan.y / density)))
        if (zoom != 1f && centroid != Offset.Unspecified) {
            core.send(Intent.Zoom(Point(centroid.x / density, centroid.y / density), zoom.toDouble()))
        }
        event.changes.forEach { it.consume() }
    }
}

/** Draws on the GL thread; the session is locked for each frame. */
private class Renderer(
    private val core: Core,
    private val density: Double,
    private val again: () -> Unit,
) : GLSurfaceView.Renderer {
    private var width = 1
    private var height = 1

    override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) {
        // A new context: the renderer sets itself up again.
        core.glLost()
    }

    override fun onSurfaceChanged(gl: GL10?, width: Int, height: Int) {
        this.width = width
        this.height = height
        core.resized(width / density, height / density)
    }

    override fun onDrawFrame(gl: GL10?) {
        if (core.draw(Frame(width, height, density))) again()
    }
}
