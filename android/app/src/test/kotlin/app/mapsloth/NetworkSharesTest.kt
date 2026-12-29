package app.mapsloth

import android.content.Context
import android.os.Looper
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.KnownServer
import app.mapsloth.bridge.NetworkShares
import app.mapsloth.bridge.OfflineException
import app.mapsloth.bridge.Server
import app.mapsloth.bridge.ShareClient
import app.mapsloth.bridge.ShareEntry
import app.mapsloth.bridge.Sought
import app.mapsloth.bridge.UnlistedException
import app.mapsloth.platform.SmbShareClient
import app.mapsloth.ui.App
import app.mapsloth.ui.MapSlothTheme
import app.mapsloth.ui.SharesDialog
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

/** A server with the folders in [files] as its shares, until it is [down]. */
private class FakeServer(private val files: File) : ShareClient {
    var down = false
    var secretive = false
    var asked = 0

    /** How many of the next questions get no answer. */
    @Volatile var hiccups = 0

    /** Android refuses to use the network there. */
    @Volatile var askedOnMainThread = false

    private fun file(server: Server, path: String): File {
        asked++
        if (Looper.myLooper() == Looper.getMainLooper()) askedOnMainThread = true
        if (down || hiccups-- > 0) throw OfflineException("no route")
        if (server.password != "secret") throw IOException("wrong password")
        return existing(path)
    }

    private fun existing(path: String) =
        File(files, path).also { if (!it.exists()) throw FileNotFoundException(path) }

    private fun path(file: File) = file.relativeTo(files).path

    override fun list(server: Server, path: String): List<ShareEntry> {
        val folder = file(server, path)
        if (secretive && path.isEmpty()) throw UnlistedException("not told")
        return folder.listFiles().orEmpty().map { ShareEntry(it.name, path(it), it.isDirectory) }
    }

    override fun find(server: Server, path: String, extensions: List<String>): List<String> =
        file(
            server,
            path
        ).walk().filter { file -> extensions.any { file.name.endsWith(it) } }.map(::path).sorted().toList()

    override fun size(server: Server, path: String): Long = file(server, path).length()

    override fun read(server: Server, path: String, offset: Long, length: Int): ByteArray =
        file(server, path).readBytes().copyOfRange(offset.toInt(), offset.toInt() + length)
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

    /** Shares `maps` (two folders with packs, one pack beside them, a note) and `films`. */
    private fun files(): File = tmp.newFolder("files").also { files ->
        for (pack in listOf("maps/caves/a", "maps/caves/deep/b", "maps/towns/c", "maps/d")) {
            File(files, "$pack.dungeondraft_pack").apply { parentFile!!.mkdirs() }.writeText("0123456789")
        }
        File(files, "maps/note.txt").writeText("no pack")
        File(files, "films").mkdir()
    }

    private fun NetworkShares.names() = shown!!.entries.map { it.name }

    @Test
    fun foldersAndPacksArePickedOnTheWayThroughAServer() = runBlocking {
        val vault = MemoryVault()
        val found = mutableListOf<String>()
        val shares = NetworkShares(FakeServer(files()), vault, { found += it }, Dispatchers.Unconfined) {}
        shares.connect(" nas ", "4450", "me", "secret")
        assertEquals(listOf("films", "maps"), shares.names())
        shares.browse(shares.shown!!.server, "maps")
        val inOrder = listOf("caves", "towns", "d.dungeondraft_pack", "note.txt")
        assertEquals("folders, packs, the rest", inOrder, shares.names())
        val packsThere = shares.shown!!.entries.filter { Sought.PACKS.takes(it) }
        assertEquals(listOf("d.dungeondraft_pack"), packsThere.map { it.name })
        shares.pick("maps/caves")
        shares.browse(shares.shown!!.server, "maps/towns")
        shares.pick("maps/towns/c.dungeondraft_pack")
        shares.up()
        assertEquals("maps", shares.shown!!.path)
        shares.pick("maps/d.dungeondraft_pack")
        shares.pick("maps/d.dungeondraft_pack")

        assertTrue(shares.importPicked())
        val packs = listOf("caves/a", "caves/deep/b", "towns/c").map { "smb://nas:4450/maps/$it.dungeondraft_pack" }
        assertEquals(packs, found)
        assertEquals(null, shares.shown)

        // A server is there once, whatever is imported from it, also after a restart.
        shares.browse(shares.all.single().server, "maps")
        shares.pick("maps/towns")
        assertTrue(shares.importPicked())
        val restarted = NetworkShares(FakeServer(tmp.root), vault, {}, Dispatchers.Unconfined) {}
        val server = Server("nas:4450", "me", "secret")
        assertEquals(listOf(KnownServer(server, listOf("maps/caves", "maps/towns"))), restarted.all)
    }

    @Test
    fun addressesAreReadAsPeopleWriteThem() = runBlocking {
        val files = files()
        val addresses = listOf("nas/maps/caves", "\\\\nas\\maps\\caves", "smb://nas/maps/caves/", "nas:445/maps/caves")
        for (address in addresses) {
            val shares = NetworkShares(FakeServer(files), MemoryVault(), {}, Dispatchers.Unconfined) {}
            shares.connect(address, "445", "", "secret")
            assertEquals("smb://nas/maps/caves", shares.shown!!.run { server.address(path) })
        }
    }

    @Test
    fun aServerThatDoesNotTellItsSharesShowsThoseUsed() = runBlocking {
        val client = FakeServer(files()).apply { secretive = true }
        val shares = NetworkShares(client, MemoryVault(), {}, Dispatchers.Unconfined) {}
        shares.connect("nas", "", "me", "secret")
        assertEquals("not told", shares.note)
        shares.connect("nas/maps", "", "me", "secret")
        shares.pick("maps/caves")
        assertTrue(shares.importPicked())
        shares.browse(shares.all.single().server)
        assertEquals(listOf("maps"), shares.names())
    }

    @Test
    fun sharesKeptByFolderBecomeOneServer() {
        val vault = MemoryVault()
        val old = listOf("maps/caves", "maps/towns").joinToString { path ->
            """{"address":"smb://nas/$path","user":"me","password":"secret"}"""
        }
        vault.set("network-shares", "[$old]")
        val shares = NetworkShares(NoShares, vault, {}, Dispatchers.Unconfined) {}
        val places = listOf("maps/caves", "maps/towns")
        assertEquals(listOf(KnownServer(Server("nas", "me", "secret"), places)), shares.all)
    }

    @Test
    fun aServerThatIsGoneIsToldOnceAndNotAskedForEveryImage() = runBlocking {
        val server = FakeServer(files())
        val vault = MemoryVault()
        val said = mutableListOf<String>()
        val found = mutableListOf<String>()
        val shares = NetworkShares(server, vault, { found += it }, Dispatchers.Unconfined) { said += it }
        shares.connect("nas", "", "me", "wrong")
        assertEquals("wrong password", shares.note)
        assertEquals("not kept", emptyList<KnownServer>(), shares.all)
        shares.connect("nas/maps", "", "me", "secret")
        shares.pick("maps/towns")
        assertTrue(shares.importPicked())
        val address = found.single()
        assertEquals("234", shares.read(address, 2, 3).decodeToString())
        assertThrows(FileNotFoundException::class.java) { shares.size("smb://other/maps/a") }

        server.hiccups = 1
        assertEquals("Wi-Fi dropped out for a moment", 10L, shares.size(address))
        assertEquals(emptyList<String>(), said)

        server.down = true
        server.asked = 0
        repeat(5) { assertThrows(OfflineException::class.java) { shares.size(address) } }
        assertEquals("once more after a moment, then not again", 2, server.asked)
        assertEquals(1, said.size)

        server.down = false
        val restarted = NetworkShares(server, vault, {}, Dispatchers.Unconfined) {}
        assertEquals(10L, restarted.size(address))
        assertTrue("refreshing tries at once", shares.refresh(shares.all.single()))
        assertEquals(10L, shares.size(address))
        shares.remove(shares.all.single())
        assertThrows(FileNotFoundException::class.java) { shares.size(address) }
        assertFalse(vault.get("network-shares")!!.contains("secret"))
    }

    @Test
    fun theDialogImportsATickedPackIntoTheLibrary() {
        val files = tmp.newFolder("files")
        val pack = "maps/packs/scenario.dungeondraft_pack"
        scenarioPack.copyTo(File(files, pack))
        val data = ApplicationProvider.getApplicationContext<Context>().filesDir
        val server = FakeServer(files)
        val core = testCore(data, tmp.newFolder("maps"), shares = server)
        compose.setContent { MapSlothTheme { App(core) } }
        press("new-map")
        press("create-map")
        compose.onNodeWithText("Library").performClick()
        press("library-import")
        press("network-shares")
        compose.onNodeWithTag("share-address").performTextInput("nas")
        compose.onNodeWithTag("share-password").performTextInput("secret")
        compose.onNodeWithTag("share-connect").performScrollTo()
        press("share-connect")
        for (entry in listOf("maps", "maps/packs", pack)) {
            waitFor { compose.onAllNodesWithTag("share-entry:$entry").fetchSemanticsNodes().isNotEmpty() }
            press("share-entry:$entry")
        }
        server.askedOnMainThread = false
        press("share-import")
        waitFor { core.library?.assets?.isNotEmpty() == true }
        assertFalse("packs are read on the main thread", server.askedOnMainThread)
        assertEquals(listOf(pack), core.shares.all.single().places)
    }

    private fun modsAreCopiedFromAShare() {
        val files = tmp.newFolder("files")
        val built = File(System.getProperty("mapsloth.scenarios")!!, "../mods/built")
        for (mod in listOf("round-room", "text-map")) {
            File(built, "$mod.slothmod").copyTo(File(files, "maps/mods/$mod.slothmod"))
        }
        scenarioPack.copyTo(File(files, "maps/a.dungeondraft_pack"))
        val data = ApplicationProvider.getApplicationContext<Context>().filesDir
        val server = FakeServer(files)
        val shared = tmp.newFolder("maps")
        val core = testCore(data, shared, shares = server)
        compose.setContent { MapSlothTheme { App(core) } }
        press("new-map")
        press("create-map")
        press("more")
        compose.onNodeWithTag("mods").performScrollTo()
        press("mods")
        press("install-mods")
        press("mods-share")
        compose.onNodeWithTag("share-address").performScrollTo().performTextInput("nas/maps")
        compose.onNodeWithTag("share-password").performScrollTo().performTextInput("secret")
        compose.onNodeWithTag("share-connect").performScrollTo()
        press("share-connect")
        waitFor { compose.onAllNodesWithTag("share-tick:maps/mods").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("a.dungeondraft_pack (no mod)").assertExists()
        press("share-tick:maps/mods")
        server.askedOnMainThread = false
        press("share-import")
        // Each is asked about.
        repeat(2) {
            waitFor { compose.onAllNodesWithTag("install-mod-yes").fetchSemanticsNodes().isNotEmpty() }
            press("install-mod-yes")
        }
        waitFor { core.mods.size == 2 }
        assertFalse("mods are read on the main thread", server.askedOnMainThread)
        val installed = listOf("example.round-room.slothmod", "example.text-map.slothmod")
        assertEquals(installed, File(shared, "Mods").list()!!.sorted())
        assertEquals("only packs are refreshed", emptyList<String>(), core.shares.all.single().places)

        // They run without the server.
        server.down = true
        waitFor { core.tools.any { it.id == "mod:example.round-room:round-room" } }
    }

    @Test
    fun modsAreCopiedFromAShareOnATablet() = modsAreCopiedFromAShare()

    @Test
    @Config(qualifiers = "w780dp-h318dp-land-mdpi")
    fun modsAreCopiedFromAShareOnAPhone() = modsAreCopiedFromAShare()

    /** The list once had room for a single row there, with the packs below it. */
    @Test
    @Config(qualifiers = "w780dp-h318dp-land-mdpi")
    fun aFolderHasRoomForItsPacksOnAPhone() {
        val files = tmp.newFolder("files")
        val folder = "maps/roleplaying/dungeondraft/packs"
        File(files, "$folder/old").mkdirs()
        val packs = listOf("a", "b", "c").map { "$folder/$it.dungeondraft_pack" }
        for (file in packs + "$folder/c.zip") File(files, file).writeText("0123456789")
        val shares = NetworkShares(FakeServer(files), MemoryVault(), {}, Dispatchers.Unconfined) {}
        runBlocking { shares.connect("192.168.178.20/$folder", "", "me", "secret") }
        compose.setContent { MapSlothTheme { SharesDialog(shares, importing = null) {} } }
        packs.forEach { compose.onNodeWithTag("share-entry:$it").assertIsDisplayed() }
        press("share-entry:${packs[2]}")
        compose.onNodeWithTag("share-entries").performScrollToNode(hasTestTag("share-entry:$folder/c.zip"))
        press("share-entry:$folder/c.zip")
        assertEquals("a file that is no pack can't be ticked", setOf(packs[2]), shares.picked)
    }

    private fun waitFor(done: () -> Boolean) = compose.waitUntil(20_000) {
        shadowOf(Looper.getMainLooper()).idle()
        done()
    }

    private fun press(tag: String) {
        compose.onNodeWithTag(tag).performClick()
        compose.waitForIdle()
    }

    /** Against a real server, which `android/test-samba.sh` starts; CI does. */
    @Test
    fun packsAreReadFromASambaServer() {
        val host = System.getenv("MAPSLOTH_TEST_SMB").orEmpty()
        assumeTrue("no server", host.isNotEmpty())
        val client = SmbShareClient()
        val server = Server(host, "sloth", "slow-secret")
        assertEquals(listOf(ShareEntry("packs", "packs", folder = true)), client.list(server, ""))
        assertEquals(listOf(ShareEntry("deep", "packs/deep", folder = true)), client.list(server, "packs"))
        val pack = "packs/deep/er/scenario pack.dungeondraft_pack"
        assertEquals(
            listOf(ShareEntry("scenario pack.dungeondraft_pack", pack, folder = false)),
            client.list(server, "packs/deep/er"),
        )
        assertEquals(listOf(pack), client.find(server, "packs", listOf(".dungeondraft_pack")))
        val bytes = scenarioPack.readBytes()
        assertEquals(bytes.size.toLong(), client.size(server, pack))
        assertArrayEquals(bytes, client.read(server, pack, 0, bytes.size))
        assertArrayEquals(bytes.copyOfRange(7, 107), client.read(server, pack, 7, 100))
        assertThrows(IOException::class.java) { client.read(server, pack, bytes.size - 1L, 5) }
        assertThrows(FileNotFoundException::class.java) { client.size(server, "packs/deep/no") }

        val cable = Cable(host.substringAfter(':').toInt())
        val far = server.copy(host = "127.0.0.1:${cable.port}")
        assertEquals(bytes.size.toLong(), client.size(far, pack))
        cable.cut()
        assertArrayEquals("on a new connection", bytes, client.read(far, pack, 0, bytes.size))

        val stranger = server.copy(password = "wrong")
        for (path in listOf("", "packs")) {
            val refused = assertThrows(IOException::class.java) { client.list(stranger, path) }
            assertTrue(refused.message, refused.message!!.contains("password"))
        }
        val unknown = assertThrows(IOException::class.java) { client.list(server, "nothing") }
        assertTrue(unknown.message, unknown.message!!.contains("no share"))
        assertThrows(OfflineException::class.java) { client.list(Server("127.0.0.1:1", "", ""), "") }
    }
}
