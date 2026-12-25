package app.mapsloth

import app.mapsloth.bridge.OfflineException
import app.mapsloth.bridge.Server
import app.mapsloth.bridge.ShareClient
import app.mapsloth.bridge.ShareEntry

/** No network. */
object NoShares : ShareClient {
    override fun list(server: Server, path: String): List<ShareEntry> = throw OfflineException("no network")

    override fun find(server: Server, path: String, extensions: List<String>): List<String> =
        throw OfflineException("no network")

    override fun size(server: Server, path: String): Long = throw OfflineException("no network")

    override fun read(server: Server, path: String, offset: Long, length: Int): ByteArray =
        throw OfflineException("no network")
}
