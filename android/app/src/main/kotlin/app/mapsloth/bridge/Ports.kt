package app.mapsloth.bridge

/** What [Core] needs of the device; the activity hands it Android's. */
class Ports(
    /** Keeps the connections' API keys. */
    val vault: Vault,
    /** Whose certificates count when talking to a relay. */
    val roots: Roots,
    /** Hands PDFs to a printer. */
    val printer: Printer,
    /** Hands exports to other apps. */
    val sharer: Sharer,
    /** Plays door sounds. */
    val sounds: SoundPlayer,
    /** Other builds of the app to install. */
    val builds: BuildSource,
)
