package app.mapsloth.bridge

/**
 * Tells the system and the user about background work (ADR-0138), so it
 * goes on while the app is left or the screen is off.
 */
interface WorkNotice {
    /** [text] runs, [share] of it done (`null`: can't be told). */
    fun running(text: String, share: Float?)

    /** Nothing runs any more; [result] is how the last of it went, if that is news. */
    fun over(result: String?)
}
