package app.mapsloth

import app.mapsloth.bridge.DoorSounds
import app.mapsloth.bridge.SoundPlayer
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.mapsloth_android.DoorSoundAudio
import uniffi.mapsloth_android.SoundException
import uniffi.mapsloth_session.DoorSound
import java.io.IOException

/** Door sound previews (ADR-0086): fetched once, opening then closing. */
class DoorSoundsTest {
    private val played = mutableListOf<String>()
    private val said = mutableListOf<String>()
    private var fetches = 0

    private fun sounds(
        player: SoundPlayer = SoundPlayer { played += it.decodeToString() },
        audio: () -> DoorSoundAudio = { DoorSoundAudio("open".encodeToByteArray(), "close".encodeToByteArray()) },
    ) = DoorSounds(
        fetch = {
            fetches++
            audio()
        },
        player,
        say = { said += it },
        background = { it.run() },
    )

    @Test
    fun aSoundIsFetchedOnce() {
        val sounds = sounds()
        repeat(2) { sounds.preview(DoorSound.JAIL) }
        assertEquals(listOf("open", "close", "open", "close"), played)
        assertEquals(1, fetches)
        assertEquals(emptyList<String>(), said)
    }

    @Test
    fun whatGoesWrongIsSaidAndTheNextTryWorks() {
        var trouble: SoundException? = SoundException.Failed("the world is closed")
        val sounds = sounds { trouble?.let { throw it } ?: DoorSoundAudio(ByteArray(0), ByteArray(0)) }
        sounds.preview(DoorSound.JAIL)
        assertEquals(listOf("Could not play the door sound: the world is closed"), said)
        trouble = null
        sounds.preview(DoorSound.JAIL)
        assertEquals(2, played.size)

        sounds(player = { throw IOException("no speaker") }).preview(DoorSound.JAIL)
        assertEquals("Could not play the door sound: no speaker", said.last())
    }
}
