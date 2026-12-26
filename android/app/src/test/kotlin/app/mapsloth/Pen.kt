package app.mapsloth

import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.View
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.test.junit4.ComposeContentTestRule
import androidx.compose.ui.test.onNodeWithTag

/** An S Pen over the map in [compose] and the hand that holds it, with the events Android reports for them. */
class Pen(private val compose: ComposeContentTestRule) {
    private val map = compose.onNodeWithTag("map").fetchSemanticsNode()
    private val view: View = (map.root as ViewRootForTest).view

    /** Clicks the side button, the pen hovering over the map's middle. */
    fun clickButton() {
        // A pen in the hand never keeps still; Compose skips a hover that didn't move.
        for ((moved, buttons) in listOf(0, MotionEvent.BUTTON_STYLUS_PRIMARY, 0).withIndex()) {
            send(MotionEvent.ACTION_HOVER_MOVE, middle(moved), buttons)
        }
    }

    /** Hovers over what has [tag]. */
    fun hoverOver(tag: String) {
        val over = compose.onNodeWithTag(tag).fetchSemanticsNode().boundsInRoot.center
        for (right in listOf(0f, 1f)) send(MotionEvent.ACTION_HOVER_MOVE, over + Offset(right, 0f), 0)
    }

    /** A short stroke in the map's middle, the side button [held] or not. */
    fun stroke(held: Boolean) {
        val buttons = if (held) MotionEvent.BUTTON_STYLUS_PRIMARY else 0
        send(MotionEvent.ACTION_DOWN, middle(0), buttons)
        send(MotionEvent.ACTION_MOVE, middle(MOVED), buttons)
        send(MotionEvent.ACTION_UP, middle(MOVED), buttons)
    }

    /** A finger's stroke in the map's middle, [later] ms after now. */
    fun finger(later: Long) {
        for ((action, moved) in listOf(
            MotionEvent.ACTION_DOWN to 0,
            MotionEvent.ACTION_MOVE to MOVED,
            MotionEvent.ACTION_UP to MOVED,
        )) {
            send(action, middle(moved), 0, MotionEvent.TOOL_TYPE_FINGER, later)
        }
    }

    private fun middle(right: Int) = map.boundsInRoot.center + Offset(right.toFloat(), 0f)

    private fun send(
        action: Int,
        place: Offset,
        buttons: Int,
        tool: Int = MotionEvent.TOOL_TYPE_STYLUS,
        later: Long = 0,
    ) {
        val pointer = MotionEvent.PointerProperties().apply {
            id = 0
            toolType = tool
        }
        val at = MotionEvent.PointerCoords().apply {
            x = place.x
            y = place.y
            pressure = 1f
        }
        val now = SystemClock.uptimeMillis() + later
        val stylus = tool == MotionEvent.TOOL_TYPE_STYLUS
        val source = if (stylus) InputDevice.SOURCE_STYLUS else InputDevice.SOURCE_TOUCHSCREEN
        val event = MotionEvent.obtain(
            now, now, action, 1, arrayOf(pointer), arrayOf(at),
            0, buttons, 1f, 1f, 0, 0, source, 0,
        )
        compose.runOnUiThread {
            if (action == MotionEvent.ACTION_HOVER_MOVE) {
                view.dispatchGenericMotionEvent(event)
            } else {
                view.dispatchTouchEvent(event)
            }
        }
        event.recycle()
        compose.waitForIdle()
    }

    private companion object {
        /** How far a stroke goes, in pixels. */
        const val MOVED = 60
    }
}
