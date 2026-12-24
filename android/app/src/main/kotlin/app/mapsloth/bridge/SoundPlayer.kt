package app.mapsloth.bridge

import java.io.IOException

/** Plays sounds through the tablet's speaker. */
fun interface SoundPlayer {
    /** Plays the Ogg Vorbis file [ogg] and returns when it's done (not on the main thread). */
    @Throws(IOException::class)
    fun play(ogg: ByteArray)
}
