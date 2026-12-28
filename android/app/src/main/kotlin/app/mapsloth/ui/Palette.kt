package app.mapsloth.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import uniffi.mapsloth_session.Color
import uniffi.mapsloth_session.SelectionColor
import java.util.Locale
import kotlin.math.atan2
import kotlin.math.hypot
import android.graphics.Color as AndroidColor
import androidx.compose.ui.graphics.Color as UiColor

/** How many digits `rrggbb` has. */
private const val HEX_DIGITS = 6

/** `#rrggbb` as the session's colour. */
fun colorOf(hex: String): Color? {
    val digits = hex.removePrefix("#")
    if (digits.length != HEX_DIGITS || digits.length == hex.length) return null
    return digits.toIntOrNull(radix = 16)?.let(::colorOf)
}

/** Android's packed `0xaarrggbb` as the session's colour, opaque. */
private fun colorOf(argb: Int): Color = Color(
    AndroidColor.red(argb).toUByte(),
    AndroidColor.green(argb).toUByte(),
    AndroidColor.blue(argb).toUByte(),
    UByte.MAX_VALUE,
)

/** `#rrggbb` of the colour. */
private fun Color.hex(): String =
    String.format(Locale.ROOT, "#%02x%02x%02x", r.toInt(), g.toInt(), b.toInt())

/** The session's colour for Compose. */
fun Color.ui(): UiColor = UiColor(r.toInt(), g.toInt(), b.toInt(), a.toInt())

/**
 * The palette (the desktop's, ADR-0063's swatches from the session):
 * its colours, then the assets' own colours; the [current] one ringed, if it is one.
 * [onPick] gets `null` for the assets' own colours.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PaletteRow(
    swatches: List<String>,
    current: SelectionColor,
    hint: String?,
    tag: String,
    onPick: (Color?) -> Unit,
    modifier: Modifier = Modifier,
) {
    val one = (current as? SelectionColor.One)?.v1
    val own = current is SelectionColor.One && one == null
    Column(modifier.testTag(tag), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            for (hex in swatches) {
                val color = colorOf(hex) ?: continue
                Swatch(color.ui(), on = one == color, label = hex) { onPick(color) }
            }
            // The assets' own colours: a struck-through swatch.
            Swatch(null, on = own, label = "The assets' own colours") { onPick(null) }
            // Any colour: the wheel (with the current one if it's none of these).
            val custom = one?.takeIf { c -> swatches.none { colorOf(it) == c } }
            WheelSwatch(custom, one, onPick)
        }
        if (!hint.isNullOrEmpty()) {
            Text(hint, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
        }
    }
}

@Composable
private fun Swatch(fill: UiColor?, on: Boolean, label: String, onClick: () -> Unit) {
    val ring = if (on) MaterialTheme.colorScheme.onSurface else UiColor.Transparent
    val line = MaterialTheme.colorScheme.outline
    Box(
        Modifier.size(36.dp).clip(CircleShape)
            .border(2.dp, ring, CircleShape)
            .clickable(onClick = onClick)
            .semantics {
                selected = on
                contentDescription = label
            },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier.size(28.dp).clip(CircleShape)
                .background(fill ?: MaterialTheme.colorScheme.surfaceVariant)
                .border(1.dp, line, CircleShape)
                .then(
                    if (fill == null) {
                        Modifier.drawBehind {
                            drawLine(
                                line,
                                Offset(size.width * 0.2f, size.height * 0.8f),
                                Offset(size.width * 0.8f, size.height * 0.2f),
                                2.dp.toPx()
                            )
                        }
                    } else {
                        Modifier
                    },
                ),
        )
    }
}

/** Hue around the wheel (0° right, clockwise), saturation outward. */
private val HUES = listOf(
    UiColor.Red,
    UiColor.Yellow,
    UiColor.Green,
    UiColor.Cyan,
    UiColor.Blue,
    UiColor.Magenta,
    UiColor.Red,
)

/**
 * The palette's last swatch: a small colour wheel (the desktop's); a
 * custom current colour shows as a dot in it. A tap opens the picker.
 */
@Composable
private fun WheelSwatch(custom: Color?, current: Color?, onPick: (Color?) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val ring = if (custom != null) MaterialTheme.colorScheme.onSurface else UiColor.Transparent
    Box(
        Modifier.size(36.dp).clip(CircleShape).border(2.dp, ring, CircleShape)
            .clickable { open = true }
            .testTag("colour-wheel")
            .semantics { contentDescription = "Any colour" },
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(28.dp).clip(CircleShape).background(Brush.sweepGradient(HUES)))
        if (custom != null) Box(Modifier.size(12.dp).clip(CircleShape).background(custom.ui()))
    }
    if (open) {
        ColorPicker(current, onDismiss = { open = false }) {
            open = false
            onPick(it)
        }
    }
}

/** The colour wheel: hue and saturation on the wheel, value on a slider, or hex; Apply picks it. */
@Composable
private fun ColorPicker(start: Color?, onDismiss: () -> Unit, onApply: (Color) -> Unit) {
    val hsv = remember {
        FloatArray(3).also {
            val c = start ?: Color(255u, 255u, 255u, 255u)
            AndroidColor.RGBToHSV(c.r.toInt(), c.g.toInt(), c.b.toInt(), it)
        }
    }
    var hue by remember { mutableFloatStateOf(hsv[0]) }
    var sat by remember { mutableFloatStateOf(hsv[1]) }
    var value by remember { mutableFloatStateOf(hsv[2]) }
    val argb = AndroidColor.HSVToColor(floatArrayOf(hue, sat, value))
    val picked = colorOf(argb)
    var hex by remember(picked) {
        mutableStateOf(picked.hex())
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Any colour") },
        text = {
            Column(
                verticalArrangement = Arrangement.spacedBy(12.dp),
                horizontalAlignment = Alignment.CenterHorizontally
            ) {
                fun at(p: Offset, size: Float) {
                    val c = size / 2
                    val (dx, dy) = p.x - c to p.y - c
                    hue = ((Math.toDegrees(atan2(dy, dx).toDouble()) + 360) % 360).toFloat()
                    sat = (hypot(dx, dy) / c).coerceIn(0f, 1f)
                }
                Box(
                    Modifier.size(200.dp).clip(CircleShape)
                        .background(Brush.sweepGradient(HUES))
                        .background(Brush.radialGradient(listOf(UiColor.White, UiColor.Transparent)))
                        .pointerInput(Unit) {
                            detectTapGestures { at(it, size.width.toFloat()) }
                        }
                        .pointerInput(Unit) {
                            detectDragGestures { change, _ -> at(change.position, size.width.toFloat()) }
                        }
                        .testTag("wheel"),
                ) {
                    // Darker as the value drops, as the desktop's wheel.
                    Box(Modifier.size(200.dp).background(UiColor.Black.copy(alpha = 1f - value)))
                    // The picked point: a ring of 14 dp, as on the desktop.
                    val r = 100.dp
                    val angle = Math.toRadians(hue.toDouble())
                    Box(
                        Modifier.offset {
                            val x = r + r * (kotlin.math.cos(angle) * sat).toFloat() - 7.dp
                            val y = r + r * (kotlin.math.sin(angle) * sat).toFloat() - 7.dp
                            IntOffset(x.roundToPx(), y.roundToPx())
                        }.size(14.dp).clip(CircleShape).background(picked.ui())
                            .border(2.dp, MaterialTheme.colorScheme.onSurface, CircleShape),
                    )
                }
                ValueSlider(
                    value.toDouble(),
                    0.0,
                    1.0,
                    onChange = { value = it.toFloat() },
                    modifier = Modifier.width(220.dp)
                )
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp)
                ) {
                    Box(Modifier.size(32.dp).clip(CircleShape).background(picked.ui()))
                    OutlinedTextField(
                        value = hex,
                        onValueChange = { text ->
                            hex = text
                            colorOf(if (text.startsWith("#")) text else "#$text")?.let {
                                val out = FloatArray(3)
                                AndroidColor.RGBToHSV(it.r.toInt(), it.g.toInt(), it.b.toInt(), out)
                                hue = out[0]
                                sat = out[1]
                                value = out[2]
                            }
                        },
                        singleLine = true,
                        modifier = Modifier.width(140.dp),
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = { onApply(picked) }) { Text("Apply") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}
