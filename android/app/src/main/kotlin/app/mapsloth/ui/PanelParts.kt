package app.mapsloth.ui

import uniffi.mapsloth_session.ToolPanel
import uniffi.mapsloth_session.Widget

/** A panel's parts: settings for new elements, the selection's, the footer. */
data class PanelParts(val own: List<Widget>, val selected: List<Widget>, val footer: List<Widget>) {
    /** Whether there is anything beside the selection's section. */
    val hasOwn: Boolean get() = own.isNotEmpty() || footer.isNotEmpty()
}

/**
 * Splits [panel] as the designs show it, one panel at a time so the map
 * keeps its room: a tool's panel beside the rail (its settings, then the
 * selected element's section, the footer always in view); a panel that
 * is all about the selection (the Select tool's, or one shown for it) is
 * the inspector at the right.
 */
fun parts(panel: ToolPanel): PanelParts {
    val widgets = panel.panel.widgets
    val footer = panel.panel.footerFrom?.toInt()?.coerceIn(0, widgets.size) ?: widgets.size
    val selected = panel.panel.selectedFrom?.toInt()?.coerceIn(0, footer)
    // All of it is about the selection (the Select tool's): an inspector.
    return if (panel.inspects || (selected == 0 && footer == widgets.size)) {
        PanelParts(emptyList(), widgets.subList(selected ?: 0, footer), emptyList())
    } else {
        PanelParts(widgets.subList(0, footer), emptyList(), widgets.subList(footer, widgets.size))
    }
}
