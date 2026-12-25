package app.mapsloth

import app.mapsloth.platform.ServiceException
import app.mapsloth.platform.ServicePipe
import app.mapsloth.platform.shareNames
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder

private const val BOUND = 12
private const val ANSWER = 2
private const val FAULT = 3
private const val HIDDEN = Int.MIN_VALUE

/** The server service's list of shares (ADR-0129), without a server. */
class ShareNamesTest {
    /** Gives [parts] one after another, [atOnce] bytes a read. */
    private class Answers(parts: List<ByteArray>, private val atOnce: Int = 4280) : ServicePipe {
        private val left = parts.map(ByteBuffer::wrap).toMutableList()

        override fun write(message: ByteArray) = Unit

        override fun read(into: ByteArray): Int {
            val part = left.firstOrNull() ?: return 0
            val count = minOf(atOnce, part.remaining(), into.size)
            part.get(into, 0, count)
            if (!part.hasRemaining()) left.removeAt(0)
            return count
        }
    }

    private fun bytes(fill: ByteBuffer.() -> Unit): ByteArray =
        ByteBuffer.allocate(1000).order(ByteOrder.LITTLE_ENDIAN).apply(fill).let { it.array().copyOf(it.position()) }

    private fun part(kind: Int, body: ByteArray, last: Boolean = true) = bytes {
        put(5).put(0).put(kind.toByte()).put(if (last) 2 else 0).putInt(0x10)
        putShort((24 + body.size).toShort()).putShort(0).putInt(1)
        putLong(0).put(body)
    }

    private fun ByteBuffer.putText(text: String) {
        putInt(text.length + 1).putInt(0).putInt(text.length + 1)
        "$text\u0000".forEach(::putChar)
        if (text.length % 2 == 0) putShort(0)
    }

    private fun list(vararg shares: Pair<String, Int>) = bytes {
        putInt(1).putInt(1).putInt(1).putInt(shares.size).putInt(1).putInt(shares.size)
        shares.forEach { putInt(1).putInt(it.second).putInt(1) }
        shares.forEach {
            putText(it.first)
            putText("a remark")
        }
        putInt(shares.size).putInt(0).putInt(0)
    }

    @Test
    fun sharesWithFilesAreNamedHoweverTheAnswerIsCut() {
        val list = list("packs" to 0, "printer" to 1, "C$" to HIDDEN, "maps" to 0, "IPC$" to HIDDEN + 3)
        val parts = listOf(
            part(BOUND, ByteArray(20)),
            part(ANSWER, list.copyOf(50), last = false),
            part(ANSWER, list.copyOfRange(50, list.size)),
        )
        assertEquals(listOf("packs", "maps"), shareNames(Answers(parts)))
        assertEquals(listOf("packs", "maps"), shareNames(Answers(parts, atOnce = 7)))
    }

    @Test
    fun whatIsNoListIsRefused() {
        val bound = part(BOUND, ByteArray(20))
        val broken = list("packs" to 0)
        val wrong = listOf(
            listOf(part(FAULT, ByteArray(8))),
            listOf(bound, part(FAULT, ByteArray(8))),
            listOf(bound),
            listOf(bound, part(ANSWER, broken.copyOf(50))),
            listOf(bound, part(ANSWER, bytes { repeat(6) { putInt(Int.MAX_VALUE) } })),
        )
        for (answers in wrong) {
            assertThrows(ServiceException::class.java) { shareNames(Answers(answers)) }
        }
    }
}
