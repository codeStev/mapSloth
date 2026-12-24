package app.mapsloth.ui

import androidx.compose.material3.Slider
import androidx.compose.material3.SliderState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier

/** The least a slider's range spans: Material refuses an empty one. */
private const val LEAST_SPAN = 0.0001f

/** A slider showing [value], which its owner keeps and [onChange] changes. */
@Composable
fun ValueSlider(
    value: Double,
    min: Double,
    max: Double,
    onChange: (Double) -> Unit,
    modifier: Modifier = Modifier,
    onDone: (() -> Unit)? = null,
) {
    val range = min.toFloat()..max.toFloat().coerceAtLeast(min.toFloat() + LEAST_SPAN)
    val state = remember(range) { SliderState(value.toFloat(), trackRange = range) }
    state.value = value.toFloat()
    Slider(state, onValueChange = { onChange(it.toDouble()) }, modifier = modifier, onValueChangeFinished = onDone)
}
