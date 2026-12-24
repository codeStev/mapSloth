package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.NetworkShares
import app.mapsloth.bridge.OfflineException
import app.mapsloth.bridge.Share
import app.mapsloth.bridge.ShareClient
import app.mapsloth.platform.SmbShareClient
import app.mapsloth.ui.App
import app.mapsloth.ui.MapSlothTheme
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread

/** A server with the files of the folder [files], in the share `maps`, until it is [down]. */
private class FakeServer(private val files: File) : ShareClient {
    var down = false
    var asked = 0

    private fun file(address: String): File {
        asked++
        if (down) throw OfflineException("no route")
        return File(files, address.substringAfter("/maps/")).also {
            if (!it.exists()) throw FileNotFoundException(address)
        }
    }

    override fun list(share: Share, extension: String): List<String> {
        if (down) throw OfflineException("no route")
        if (share.password != "secret") throw IOException("wrong password")
        return files.walk().filter { it.name.endsWith(extension) }
            .map { "smb://${share.server}/maps/${it.relativeTo(files).path}" }.toList()
    }

    override fun size(share: Share, address: String): Long = file(address).length()

    override fun read(share: Share, address: String, offset: Long, length: Int): ByteArray =
        file(address).readBytes().copyOfRange(offset.toInt(), offset.toInt() + length)
}

/** Passes connections on to [target], until it cuts them. */
private class Cable(private val target: Int) {
    private val sockets = CopyOnWriteArrayList<Socket>()
    private val server = ServerSocket(0, 0, InetAddress.getLoopbackAddress())
    val port = server.localPort

    init {
        thread(isDaemon = true) {
            while (true) {
                val near = server.accept()
                val far = Socket("127.0.0.1", target)
                sockets += listOf(near, far)
                pass(near, far)
                pass(far, near)
            }
        }
    }

    private fun pass(from: Socket, to: Socket) = thread(isDaemon = true) {
        try {
            from.getInputStream().copyTo(to.getOutputStream())
        } catch (_: IOException) {
            // Cut.
        }
    }

    fun cut() = sockets.forEach { it.close() }
}

/** Asset packs from network shares (ADR-0117). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class NetworkSharesTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private val scenarioPack = File(System.getProperty("mapsloth.scenarios")!!, "packs/synthetic.dungeondraft_pack")

    @Test
    fun addressesAreReadAsPeopleWriteThem() {
        for (text in listOf("nas/maps/my packs", "\\\\nas\\maps\\my packs", "smb://nas/maps/my packs/")) {
            assertEquals("smb://nas/maps/my packs", Share.at(text, "", "")?.address)
        }
        assertEquals(null, Share.at("nas", "", ""))
    }

    @Test
    fun aServerThatIsGoneIsToldOnceAndNotAskedForEveryImage() = runBlocking {
        val files = tmp.newFolder("files").also { File(it, "a.dungeondraft_pack").writeText("0123456789") }
        val server = FakeServer(files)
        val vault = MemoryVault()
        val said = mutableListOf<String>()
        val found = mutableListOf<String>()
        val shares = NetworkShares(server, vault, { found += it }, Dispatchers.Unconfined) { said += it }
        assertFalse(shares.add("nas/maps", "me", "wrong"))
        assertEquals("wrong password", shares.note)
        assertEquals("not kept", emptyList<Share>(), shares.all)
        assertTrue(shares.add("nas/maps", "me", "secret"))
        val address = found.single()
        assertEquals("234", shares.read(address, 2, 3).decodeToString())
        assertThrows(FileNotFoundException::class.java) { shares.size("smb://other/maps/a") }

        server.down = true
        server.asked = 0
        repeat(5) { assertThrows(OfflineException::class.java) { shares.size(address) } }
        assertEquals(1, server.asked)
        assertEquals(1, said.size)

        server.down = false
        val restarted = NetworkShares(server, vault, {}, Dispatchers.Unconfined) {}
        assertEquals(10L, restarted.size(address))
        assertTrue("importing again tries at once", shares.import(shares.all.single()))
        assertEquals(10L, shares.size(address))
        shares.remove(shares.all.single())
        assertThrows(FileNotFoundException::class.java) { shares.size(address) }
        assertFalse(vault.get("network-shares")!!.contains("secret"))
    }

    @Test
    fun theDialogImportsAShareIntoTheLibrary() {
        val files = tmp.newFolder("files")
        scenarioPack.copyTo(File(files, "packs/scenario.dungeondraft_pack"))
        val data = ApplicationProvider.getApplicationContext<Context>().filesDir
        val core = testCore(data, tmp.newFolder("maps"), shares = FakeServer(files))
        compose.setContent { MapSlothTheme { App(core) } }
        press("new-map")
        press("create-map")
        compose.onNodeWithText("Library").performClick()
        press("network-shares")
        compose.onNodeWithTag("share-address").performTextInput("nas/maps")
        compose.onNodeWithTag("share-password").performTextInput("secret")
        compose.onNodeWithTag("share-add").performScrollTo()
        press("share-add")
        compose.waitUntil(20_000) {
            shadowOf(Looper.getMainLooper()).idle()
            core.library?.assets?.isNotEmpty() == true
        }
        assertEquals("smb://nas/maps", core.shares.all.single().address)
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    /** Against a real server, which `android/test-samba.sh` starts; CI does. */
    @Test
    fun packsAreReadFromASambaServer() {
        val server = System.getenv("MAPSLOTH_TEST_SMB").orEmpty()
        assumeTrue("no server", server.isNotEmpty())
        val client = SmbShareClient()
        val share = Share.at("$server/packs/deep", "sloth", "slow-secret")!!
        val address = client.list(share, ".dungeondraft_pack").single()
        assertEquals("smb://$server/packs/deep/er/scenario pack.dungeondraft_pack", address)
        val bytes = scenarioPack.readBytes()
        assertEquals(bytes.size.toLong(), client.size(share, address))
        assertArrayEquals(bytes, client.read(share, address, 0, bytes.size))
        assertArrayEquals(bytes.copyOfRange(7, 107), client.read(share, address, 7, 100))
        assertThrows(IOException::class.java) { client.read(share, address, bytes.size - 1L, 5) }
        assertThrows(FileNotFoundException::class.java) { client.size(share, "${share.address}/no") }

        val cable = Cable(server.substringAfter(':').toInt())
        val far = Share.at("127.0.0.1:${cable.port}/packs/deep", "sloth", "slow-secret")!!
        val there = client.list(far, ".dungeondraft_pack").single()
        assertEquals(bytes.size.toLong(), client.size(far, there))
        cable.cut()
        assertArrayEquals("on a new connection", bytes, client.read(far, there, 0, bytes.size))

        val stranger = Share.at("$server/packs", "sloth", "wrong")!!
        val refused = assertThrows(IOException::class.java) { client.list(stranger, "") }
        assertTrue(refused.message, refused.message!!.contains("password"))
        val nowhere = Share.at("$server/nothing", "sloth", "slow-secret")!!
        val unknown = assertThrows(IOException::class.java) { client.list(nowhere, "") }
        assertTrue(unknown.message, unknown.message!!.contains("no share"))
        assertThrows(OfflineException::class.java) { client.list(Share.at("127.0.0.1:1/packs", "", "")!!, "") }
    }
}
