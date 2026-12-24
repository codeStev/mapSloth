package app.mapsloth.bridge

import uniffi.mapsloth_android.DoorSoundAudio
import uniffi.mapsloth_android.SoundException
import uniffi.mapsloth_session.DoorSound
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executor
import java.util.concurrent.atomic.AtomicBoolean

/** The pause between a door's opening and its closing, as on the desktop. */
private const val PAUSE_MILLIS = 400L

/**
 * Door sound previews (ADR-0086): the VTT's own audio, once [fetch]ed kept,
 * played by [player] on [background]: opening, a moment, closing. [say]
 * tells the user (any thread).
 */
class DoorSounds(
    private val fetch: (DoorSound) -> DoorSoundAudio,
    private val player: SoundPlayer,
    private val say: (String) -> Unit,
    private val background: Executor = Executor { Thread(it, "door-sound").start() },
) {
    private val fetched = ConcurrentHashMap<DoorSound, DoorSoundAudio>()
    private val playing = AtomicBoolean(false)

    /** Plays [sound], unless another still plays. */
    fun preview(sound: DoorSound) {
        if (!playing.compareAndSet(false, true)) return
        background.execute {
            try {
                val audio = fetched.getOrPut(sound) { fetch(sound) }
                player.play(audio.open)
                Thread.sleep(PAUSE_MILLIS)
                player.play(audio.close)
            } catch (_: SoundException.NoSource) {
                say(
                    "Door sound previews come from your VTT: send a map to an open world once " +
                        "(⋮ › VTT connections… sets up the connection)",
                )
            } catch (e: SoundException.Failed) {
                say("Could not play the door sound: ${e.reason}")
            } catch (e: IOException) {
                say("Could not play the door sound: ${e.message}")
            } finally {
                playing.set(false)
            }
        }
    }
}
