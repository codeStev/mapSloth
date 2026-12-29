package app.mapsloth.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.Print
import uniffi.mapsloth_android.PrintView
import uniffi.mapsloth_session.Intent
import uniffi.mapsloth_session.PrintRow

private val GROUPINGS = listOf("All together", "One per level")
private val POSTER_TURNS = listOf("Whichever fits", "Upright", "On its side")
private val PAPER_TURNS = listOf("Fewest sheets", "Upright", "On its side")
private val COLOURS = listOf("Colour", "Greyscale", "Greyscale, ink saving")
private val DETAILS = listOf("150 dpi", "200 dpi", "300 dpi")
private val FLIPS = listOf("On the long edge", "On the short edge")

/** Print mode's settings (ADR-0093), in the desktop's order. */
@Composable
fun PrintPanel(core: Core, view: PrintView, modifier: Modifier = Modifier) {
    val print = core.print
    Column(modifier.background(MaterialTheme.colorScheme.surface)) {
        val low = lowScreen()
        Column(
            Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(panelPadding()),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (low) Summary(view) else Text("Print", style = MaterialTheme.typography.titleLarge)
            Levels(core, view)
            Poster(print)
            Pieces(print)
            Look(print)
            if (view.preview?.duplex == true) BothSides(print)
        }
        // On a phone the settings get the room: the summary scrolls with
        // them, and the actions are in the bar.
        if (!low || view.error.isNotEmpty()) {
            Column(Modifier.padding(panelPadding()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (view.error.isNotEmpty()) {
                    Text(view.error, Modifier.testTag("print-error"), color = MaterialTheme.colorScheme.error)
                }
                if (!low) {
                    Summary(view)
                    PrintActions(print, view)
                }
            }
        }
    }
}

/** What the print comes to: poster size, sheets. */
@Composable
private fun Summary(view: PrintView) {
    view.preview?.summary.orEmpty().forEach { Text(it, style = MaterialTheme.typography.bodySmall) }
}

/** Leaves print mode, saves the PDF or prints it. */
@Composable
internal fun PrintActions(print: Print, view: PrintView) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        TextButton(print::leave, Modifier.testTag("print-leave")) { Text("Back to map") }
        val ready = view.preview != null && !view.saving
        OutlinedButton(print::save, Modifier.testTag("print-save"), enabled = ready) {
            Text(if (view.saving) "Writing…" else "Save PDF…")
        }
        Button(print::now, Modifier.testTag("print-now"), enabled = ready) { Text("Print…") }
    }
}

@Composable
private fun Levels(core: Core, view: PrintView) {
    Section("LEVELS")
    view.rows.forEachIndexed { i, row -> Level(core, i, row) }
    val other = view.otherMap
    if (other == null) {
        OutlinedButton({ core.send(Intent.PickPrintMap) }, Modifier.testTag("print-other")) {
            Text("Levels of another map…")
        }
    } else {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Also: $other", Modifier.weight(1f))
            TextButton({ core.send(Intent.DropPrintMap) }, Modifier.testTag("print-other-drop")) { Text("Remove") }
        }
    }
    val form = core.print.form
    Choice("Posters", GROUPINGS, form.grouping, "print-grouping") { core.print.change(form.copy(grouping = it)) }
}

/** What a level is printed as. */
@Composable
private fun Level(core: Core, index: Int, row: PrintRow) {
    Choice(row.name, row.roles, row.role, "print-level:$index") {
        core.send(Intent.SetPrintRole(index.toULong(), it))
    }
    if (row.hasRoof && row.role > 0u) {
        Tick("Roof as an overlay", row.roof, "print-roof:$index") {
            core.send(Intent.SetPrintRoof(index.toULong(), it))
        }
    }
}

@Composable
private fun Poster(print: Print) {
    val form = print.form
    Section("POSTER SIZE")
    Choice("Size", print.posters, form.result, "print-poster") { print.change(form.copy(result = it)) }
    if (form.result.toInt() == print.posters.lastIndex) {
        Numbers(
            "Width (mm)" to form.resultWidth,
            "Height (mm)" to form.resultHeight,
            "print-poster",
            { print.change(form.copy(resultWidth = it)) },
            { print.change(form.copy(resultHeight = it)) },
        )
    }
    Choice("Turned", POSTER_TURNS, form.resultTurn, "print-poster-turn") { print.change(form.copy(resultTurn = it)) }
    val fit = if (form.result == 0uL) "Fit to one sheet" else "Fit to poster"
    val scales = listOf("1 inch a square", fit, "Own size")
    Choice("Scale", scales, form.scale, "print-scale") { print.change(form.copy(scale = it)) }
    if (form.scale.toInt() == scales.lastIndex) {
        val cell = Modifier.fillMaxWidth()
        CommitField("Square (mm)", form.cell, 0u, "print-cell", cell, KeyboardType.Decimal) {
            print.change(form.copy(cell = it))
        }
    }
}

@Composable
private fun Pieces(print: Print) {
    val form = print.form
    Section("PIECES (WHAT THE PRINTER PRINTS)")
    Choice("Paper", print.papers, form.piece, "print-paper") { print.change(form.copy(piece = it)) }
    if (form.piece.toInt() == print.papers.lastIndex) {
        Numbers(
            "Width (mm)" to form.pieceWidth,
            "Height (mm)" to form.pieceHeight,
            "print-paper",
            { print.change(form.copy(pieceWidth = it)) },
            { print.change(form.copy(pieceHeight = it)) },
        )
    }
    Choice("Turned", PAPER_TURNS, form.pieceTurn, "print-paper-turn") { print.change(form.copy(pieceTurn = it)) }
    Numbers(
        "Margin (mm)" to form.margin,
        "Glue (mm)" to form.overlap,
        "print-margin",
        { print.change(form.copy(margin = it)) },
        { print.change(form.copy(overlap = it)) },
    )
}

@Composable
private fun Look(print: Print) {
    val form = print.form
    Section("LOOK")
    Choice("Colour", COLOURS, form.colour, "print-colour") { print.change(form.copy(colour = it)) }
    Choice("Detail", DETAILS, form.dpi, "print-detail") { print.change(form.copy(dpi = it)) }
    Tick("Grid", form.grid, "print-grid") { print.change(form.copy(grid = it)) }
    Tick("Walls as lines", form.walls, "print-walls") { print.change(form.copy(walls = it)) }
    Tick("Level names", form.names, "print-names") { print.change(form.copy(names = it)) }
    Tick("Turn levels to fit", form.turnLevels, "print-turn") { print.change(form.copy(turnLevels = it)) }
}

@Composable
private fun BothSides(print: Print) {
    val form = print.form
    Section("BOTH SIDES")
    Choice("Printer flips", FLIPS, form.flip, "print-flip") { print.change(form.copy(flip = it)) }
    Numbers(
        "Back right by (mm)" to form.offsetX,
        "Back down by (mm)" to form.offsetY,
        "print-offset",
        { print.change(form.copy(offsetX = it)) },
        { print.change(form.copy(offsetY = it)) },
    )
}

/** A named menu. */
@Composable
private fun Choice(name: String, options: List<String>, chosen: ULong, tag: String, onPick: (ULong) -> Unit) {
    Column {
        Text(
            name,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
        OptionMenu(options.getOrElse(chosen.toInt()) { "" }, options, tag) { onPick(it.toULong()) }
    }
}

/** Two number fields side by side, each a label and its value. */
@Composable
private fun Numbers(
    first: Pair<String, String>,
    second: Pair<String, String>,
    tag: String,
    onFirst: (String) -> Unit,
    onSecond: (String) -> Unit,
) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        CommitField(first.first, first.second, 0u, "$tag-1", Modifier.weight(1f), KeyboardType.Decimal, onFirst)
        CommitField(second.first, second.second, 0u, "$tag-2", Modifier.weight(1f), KeyboardType.Decimal, onSecond)
    }
}
