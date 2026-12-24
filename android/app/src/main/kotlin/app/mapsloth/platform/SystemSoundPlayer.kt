package app.mapsloth.platform

import android.media.AudioAttributes
import android.media.MediaDataSource
import android.media.MediaPlayer
import app.mapsloth.bridge.SoundPlayer
import java.io.IOException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** No door sound is longer; a player that never reports back is given up. */
private const val LONGEST_SECONDS = 30L

/** Android's media player. */
class SystemSoundPlayer : SoundPlayer {
    override fun play(ogg: ByteArray) {
        val done = CountDownLatch(1)
        var failed = false
        val player = MediaPlayer()
        try {
            player.setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build(),
            )
            player.setOnCompletionListener { done.countDown() }
            player.setOnErrorListener { _, _, _ ->
                failed = true
                done.countDown()
                true
            }
            player.setDataSource(Bytes(ogg))
            player.prepare()
            player.start()
            if (!done.await(LONGEST_SECONDS, TimeUnit.SECONDS) || failed) throw IOException("the player gave up")
        } finally {
            player.release()
        }
    }
}

/** A file in memory. */
private class Bytes(private val bytes: ByteArray) : MediaDataSource() {
    override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
        if (position >= bytes.size) return -1
        val count = minOf(size, bytes.size - position.toInt())
        bytes.copyInto(buffer, offset, position.toInt(), position.toInt() + count)
        return count
    }

    override fun getSize(): Long = bytes.size.toLong()

    override fun close() = Unit
}
