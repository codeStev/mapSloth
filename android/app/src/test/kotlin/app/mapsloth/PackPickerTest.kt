package app.mapsloth

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.bridge.PackFiles
import app.mapsloth.bridge.PackPicker
import app.mapsloth.platform.ContentPackFiles
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException

private const val DOCUMENT = "content://cards/document/7"

/** Another app's documents: one file. */
class CardsProvider : ContentProvider() {
    override fun onCreate() = true

    override fun query(
        uri: Uri,
        projection: Array<String>?,
        selection: String?,
        selectionArgs: Array<String>?,
        sortOrder: String?,
    ): Cursor = MatrixCursor(
        arrayOf(OpenableColumns.DISPLAY_NAME)
    ).apply { addRow(arrayOf("Forest.dungeondraft_pack")) }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        val file = File(context!!.filesDir, "card")
        if (!file.exists()) throw FileNotFoundException(uri.toString())
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun getType(uri: Uri): String? = null

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<String>?) = 0

    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<String>?) = 0
}

/** Packs from the shared folder, or from Android's file picker (ADR-0116). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class PackPickerTest {
    @get:Rule val tmp = TemporaryFolder()

    private val context = ApplicationProvider.getApplicationContext<Context>()

    @Test
    fun pickedPacksAreReadThroughTheirProvider() {
        Robolectric.buildContentProvider(CardsProvider::class.java).create("cards")
        val card = File(context.filesDir, "card").apply { writeText("0123456789") }
        val files = ContentPackFiles(context)
        val address = files.keep(DOCUMENT)
        assertEquals("$DOCUMENT#/Forest.dungeondraft_pack", address)
        assertEquals("Forest.dungeondraft_pack", File(address).name)
        assertEquals(10L, files.size(address))
        assertEquals("345", files.read(address, 3, 3).decodeToString())
        assertEquals("01", files.read(address, 0, 2).decodeToString())
        assertThrows(IOException::class.java) { files.read(address, 8, 5) }

        val copy = files.copy(DOCUMENT, tmp.root, most = 10)
        assertEquals("Forest.dungeondraft_pack", copy.name)
        assertEquals("0123456789", copy.readText())
        assertThrows(IOException::class.java) { files.copy(DOCUMENT, tmp.root, most = 9) }

        card.delete()
        assertThrows(FileNotFoundException::class.java) { ContentPackFiles(context).size(address) }
    }

    @Test
    fun anImportTakesThePickedPacksOrElseTheFolders() {
        val folder = tmp.newFolder("maps")
        val pack = File(folder, "packs/Cave.dungeondraft_pack").apply { parentFile!!.mkdirs() }
        pack.writeText("x")
        File(folder, "hall.slothmap").writeText("x")
        val files = object : PackFiles {
            override fun keep(uri: String) = if (uri == "bad") throw IOException("not allowed") else "$uri#/$uri"

            override fun size(address: String) = 0L

            override fun read(address: String, offset: Long, length: Int) = ByteArray(0)

            override fun copy(uri: String, folder: File, most: Long) = File(uri)
        }
        val answers = mutableListOf<List<String>>()
        lateinit var picker: PackPicker
        picker = PackPicker(folder, files) { answers += picker.answer(listOf("dungeondraft_pack")) }

        picker.import(emptyList())
        assertEquals("cancelled", 0, answers.size)
        picker.import(listOf("a.dungeondraft_pack", "b.txt"))
        assertEquals(listOf("a.dungeondraft_pack#/a.dungeondraft_pack"), answers.last())
        assertNull(picker.note)
        picker.import(listOf("b.txt"))
        assertNotNull(picker.note)
        picker.import(listOf("bad"))
        assertEquals("Couldn't read what was picked: not allowed", picker.note)

        assertEquals(listOf(pack.path), picker.answer(listOf("dungeondraft_pack")))
        assertNull(picker.note)
    }
}
