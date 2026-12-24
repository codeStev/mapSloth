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
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.isSecondaryPressed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.viewinterop.AndroidView
import app.mapsloth.bridge.Core
import uniffi.mapsloth_android.Frame
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Point
import uniffi.mapsloth_session.PointerInput
import uniffi.mapsloth_session.PointerKind
import uniffi.mapsloth_session.PointerPhase
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10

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
 * - two fingers (or one, once a pen was used) move and zoom the view.
 */
@Composable
fun MapView(core: Core, modifier: Modifier = Modifier) {
    val density = LocalDensity.current.density.toDouble()
    val slop = LocalViewConfiguration.current.touchSlop
    val palm = remember { Palm() }
    DisposableEffect(core) {
        onDispose { core.redraw = {} }
    }
    // A pointer for the tool: where, and for a pen its pressure and end.
    fun tool(phase: PointerPhase, change: PointerInputChange, at: Offset = change.position, button: Boolean = false) {
        val (pressure, kind) = when (change.type) {
            PointerType.Stylus -> change.pressure to PointerKind.PEN
            PointerType.Eraser -> change.pressure to PointerKind.ERASER
            PointerType.Mouse -> null to PointerKind.MOUSE
            else -> null to PointerKind.TOUCH
        }
        // The pen's side button is Shift (the other mode); no Ctrl: snapping
        // is the map corner's switch.
        val place = Point(at.x / density, at.y / density)
        core.pointer(PointerInput(phase, place, button, false, pressure, kind))
    }
    Box(
        modifier
            .testTag("map")
            .onGloballyPositioned {
                val left = it.positionInWindow().x / density
                core.placed(left, it.size.width / density, it.size.height / density)
            }
            .pointerInput(core) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val pen = down.type == PointerType.Stylus || down.type == PointerType.Eraser
                    if (pen) palm.penSeen = true
                    when {
                        pen -> stroke(down, ::tool)
                        palm.penSeen -> moveView(core, density)
                        else -> fingerFirst(down, slop, ::tool) { moveView(core, density) }
                    }
                }
            }
            .pointerInput(core) {
                // A pen hovering: the tool shows where it would draw.
                awaitPointerEventScope {
                    while (true) {
                        val event = awaitPointerEvent()
                        val change = event.changes.firstOrNull() ?: continue
                        if (event.type == PointerEventType.Move && !change.pressed &&
                            change.type == PointerType.Stylus
                        ) {
                            tool(PointerPhase.HOVER, change, change.position, event.buttons.isSecondaryPressed)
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

/** The S Pen's side button (Android reports it as the secondary button). */
private val AwaitPointerEventScope.penButton: Boolean
    get() = currentEvent.buttons.isSecondaryPressed

/**
 * A tool stroke: pressed where [down] went down (dragged on to [moved] if
 * it already moved), dragging until it lifts.
 */
private suspend fun AwaitPointerEventScope.stroke(
    down: PointerInputChange,
    tool: ToTool,
    moved: PointerInputChange? = null,
) {
    val button = penButton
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

/** Moves and zooms the view with the fingers down, until all lift. */
private suspend fun AwaitPointerEventScope.moveView(core: Core, density: Double) {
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
