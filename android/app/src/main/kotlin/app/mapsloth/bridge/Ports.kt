package app.mapsloth.bridge

/** What [Core] needs of the device; the activity hands it Android's. */
class Ports(
    /** Keeps the connections' API keys. */
    val vault: Vault,
    /** Whose certificates count when talking to a relay. */
    val roots: Roots,
    /** Packs only other apps can read. */
    val files: PackFiles,
    /** Packs on network shares. */
    val shares: ShareClient,
    /** Printing, sharing, sounds. */
    val outputs: Outputs,
    /** Other builds of the app to install. */
    val builds: BuildSource,
)
