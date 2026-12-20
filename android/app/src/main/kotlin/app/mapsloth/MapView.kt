package app.mapsloth

import android.opengl.GLSurfaceView
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.viewinterop.AndroidView
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10
import uniffi.mapsloth_android.Frame
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.Point

/**
 * The map: drawn by the Rust renderer into a GLES 3 surface (ADR-0097),
 * moved with a finger and zoomed with two.
 */
@Composable
fun MapView(core: Core, modifier: Modifier = Modifier) {
    val density = LocalDensity.current.density.toDouble()
    DisposableEffect(core) {
        onDispose { core.redraw = {} }
    }
    Box(
        modifier.pointerInput(core) {
            detectTransformGestures { centroid, pan, zoom, _ ->
                core.send(Intent.Pan(Point(pan.x / density, pan.y / density)))
                if (zoom != 1f) {
                    val at = Point(centroid.x / density, centroid.y / density)
                    core.send(Intent.Zoom(at, zoom.toDouble()))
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
        core.session.glLost()
    }

    override fun onSurfaceChanged(gl: GL10?, width: Int, height: Int) {
        this.width = width
        this.height = height
        core.session.resize(width / density, height / density)
    }

    override fun onDrawFrame(gl: GL10?) {
        if (core.session.draw(Frame(width, height, density))) again()
    }
}
