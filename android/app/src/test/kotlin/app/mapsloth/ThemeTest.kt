package app.mapsloth

import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.junit4.v2.createComposeRule
import app.mapsloth.ui.MapSlothTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Text without a colour of its own is readable on the dark ground. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class ThemeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun plainTextTakesTheThemesInk() {
        var ink = Color.Unspecified
        var expected = Color.Black
        compose.setContent {
            MapSlothTheme {
                ink = LocalContentColor.current
                expected = MaterialTheme.colorScheme.onSurface
            }
        }
        compose.waitForIdle()
        assertEquals(expected, ink)
    }
}
