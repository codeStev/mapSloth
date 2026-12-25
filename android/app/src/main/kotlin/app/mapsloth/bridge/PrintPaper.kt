package app.mapsloth.bridge

/** What a PDF's pages are laid out for: the paper upright in mm, and how its back is printed. */
data class PrintPaper(
    val width: Double,
    val height: Double,
    /** Printed on both sides. */
    val twoSided: Boolean,
    /** Turned over its short edge rather than its long one. */
    val shortEdge: Boolean,
)
