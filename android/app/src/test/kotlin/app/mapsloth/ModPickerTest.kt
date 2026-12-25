package app.mapsloth

import app.mapsloth.bridge.ModPicker
import app.mapsloth.bridge.PackFiles
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException

/** Another app whose files are what their address says. */
private object EchoFiles : PackFiles {
    override fun keep(uri: String) = throw IOException("only once")

    override fun size(address: String) = throw IOException("only a stream")

    override fun read(address: String, offset: Long, length: Int) = throw IOException("only a stream")

    override fun copy(uri: String, folder: File, most: Long): File {
        if (uri == "bad") throw IOException("not allowed")
        return File(folder, "cave.slothmod").apply { writeText(uri) }
    }
}

/** Mods picked with Android's file picker (ADR-0135). */
class ModPickerTest {
    @get:Rule val tmp = TemporaryFolder()

    @Test
    fun pickedModsAreCopiedAndThenAskedAbout() = runBlocking {
        val folder = tmp.newFolder("picked")
        val old = File(folder, "0/old.slothmod").apply { parentFile!!.mkdirs() }.apply { writeText("x") }
        val answers = mutableListOf<List<String>?>()
        val said = mutableListOf<String>()
        lateinit var picker: ModPicker
        picker = ModPicker(EchoFiles, folder, { answers += picker.answer() }, Dispatchers.Unconfined) { said += it }
        assertFalse("copies of the last run go", old.exists())
        assertNull("the user is asked", picker.answer())

        picker.pick(emptyList())
        assertEquals("cancelled", 0, answers.size)
        picker.pick(listOf("one", "two"))
        assertEquals(listOf("one", "two"), answers.single()!!.map { File(it).readText() })
        assertNull(picker.answer())
        picker.pick(listOf("one", "bad"))
        assertEquals("nothing is installed", 1, answers.size)
        assertEquals(listOf("Couldn't read what was picked: not allowed"), said)
    }
}
