package app.mapsloth

import app.mapsloth.bridge.OfflineException
import app.mapsloth.bridge.Share
import app.mapsloth.bridge.ShareClient

/** No network. */
object NoShares : ShareClient {
    override fun list(share: Share, extension: String): List<String> = throw OfflineException("no network")

    override fun size(share: Share, address: String): Long = throw OfflineException("no network")

    override fun read(share: Share, address: String, offset: Long, length: Int): ByteArray =
        throw OfflineException("no network")
}
