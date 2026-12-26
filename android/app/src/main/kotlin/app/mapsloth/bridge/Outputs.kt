package app.mapsloth.bridge

/** Where things leave the app. */
class Outputs(
    /** Hands PDFs to a printer. */
    val printer: Printer,
    /** Hands exports to other apps. */
    val sharer: Sharer,
    /** Plays door sounds. */
    val sounds: SoundPlayer,
    /** Tells about background work. */
    val work: WorkNotice,
)
