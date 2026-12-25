package app.mapsloth.platform

import java.nio.BufferUnderflowException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.UUID

/** The pipe of the server service, which knows the shares. */
internal const val SERVER_SERVICE = "srvsvc"

/** The largest message part the server may send. */
private const val PART = 4280

private const val REQUEST = 0
private const val RESPONSE = 2
private const val BIND = 11
private const val BIND_ACCEPTED = 12

private const val FIRST_PART = 1
private const val LAST_PART = 2

/** A message's head, and a response's: before what the call returns. */
private const val HEAD = 16
private const val RESPONSE_HEAD = 24

/** Where the head says what the message is, which part, and how long the part is. */
private const val KIND_AT = 2
private const val PLACE_AT = 3
private const val LENGTH_AT = 8

/** The protocol's version, and how numbers are written: little-endian. */
private const val VERSION: Byte = 5
private const val LITTLE = 0x10

/** `NetrShareEnum`'s number in the service, and the kind of list asked for (names and types). */
private const val SHARE_ENUM = 15
private const val NAMES_AND_TYPES = 1

/** A share's type: files have 0 in the low byte; hidden ones (`C$`) the top bit. */
private const val KIND = 0xFF
private const val HIDDEN = Int.MIN_VALUE

/** The numbers before the list of shares. */
private const val LIST_HEAD = 3

/** The bytes of a share's three numbers. */
private const val SHARE_SIZE = 12

private val SERVICE = UUID.fromString("4b324fc8-1670-01d3-1278-5a47bf6ee188") to 3
private val ENCODING = UUID.fromString("8a885d04-1ceb-11c9-9fe8-08002b104860") to 2

/** The service refused, or answered what can't be read. */
internal class ServiceException(message: String, cause: Throwable? = null) : Exception(message, cause)

/** A pipe to a service: writes a message, reads what came (up to the array's size). */
internal interface ServicePipe {
    fun write(message: ByteArray)

    fun read(into: ByteArray): Int
}

/**
 * Asks a server for its shares with files (ADR-0129): the one remote
 * procedure call MapSloth needs, `NetrShareEnum` of MS-SRVS over DCE/RPC,
 * which smbj doesn't have.
 */
internal fun shareNames(pipe: ServicePipe): List<String> = try {
    pipe.write(message(BIND, bind()))
    if (part(pipe).get(KIND_AT).toInt() != BIND_ACCEPTED) throw ServiceException("the server doesn't list its shares")
    pipe.write(message(REQUEST, shareEnum()))
    names(answer(pipe))
} catch (e: BufferUnderflowException) {
    throw ServiceException("the server's list of shares can't be read", e)
}

private fun buffer(size: Int) = ByteBuffer.allocate(size).order(ByteOrder.LITTLE_ENDIAN)

private fun ByteBuffer.written(): ByteArray = array().copyOf(position())

/** One message of the kind [kind], in one part. */
private fun message(kind: Int, body: ByteArray): ByteArray = buffer(HEAD + body.size)
    .put(VERSION).put(0).put(kind.toByte()).put((FIRST_PART or LAST_PART).toByte())
    .putInt(LITTLE)
    .putShort((HEAD + body.size).toShort()).putShort(0)
    .putInt(1)
    .put(body)
    .array()

/** Names the service to talk to, and the encoding. */
private fun bind(): ByteArray = buffer(PART)
    .putShort(PART.toShort()).putShort(PART.toShort())
    .putInt(0)
    .putInt(1)
    .putShort(0).putShort(1)
    .putInterface(SERVICE)
    .putInterface(ENCODING)
    .written()

private fun ByteBuffer.putInterface(which: Pair<UUID, Int>): ByteBuffer {
    val high = which.first.mostSignificantBits
    putInt((high ushr Int.SIZE_BITS).toInt()).putShort((high ushr Short.SIZE_BITS).toShort()).putShort(high.toShort())
    // The second half goes byte by byte, not as a number.
    order(ByteOrder.BIG_ENDIAN).putLong(which.first.leastSignificantBits).order(ByteOrder.LITTLE_ENDIAN)
    return putInt(which.second)
}

private fun shareEnum(): ByteArray {
    val call = buffer(PART)
        // The server itself, the kind of list twice, an empty list to fill.
        .putInt(0)
        .putInt(NAMES_AND_TYPES).putInt(NAMES_AND_TYPES)
        .putInt(1).putInt(0).putInt(0)
        // As long as it gets, from the start.
        .putInt(-1)
        .putInt(0)
        .written()
    return buffer(PART).putInt(call.size).putShort(0).putShort(SHARE_ENUM.toShort()).put(call).written()
}

/** The next part of a message. */
private fun part(pipe: ServicePipe): ByteBuffer {
    val part = buffer(PART)
    val piece = ByteArray(PART)
    while (part.position() < HEAD || part.position() < part.getShort(LENGTH_AT)) {
        val count = pipe.read(piece)
        if (count <= 0 || count > part.remaining()) throw ServiceException("the server's list of shares broke off")
        part.put(piece, 0, count)
    }
    part.flip()
    return part
}

/** What the call returns, its parts joined. */
private fun answer(pipe: ServicePipe): ByteBuffer {
    var all = ByteArray(0)
    do {
        val part = part(pipe)
        if (part.get(KIND_AT).toInt() != RESPONSE) throw ServiceException("the server doesn't list its shares")
        val last = part.get(PLACE_AT).toInt() and LAST_PART != 0
        all += part.array().copyOfRange(RESPONSE_HEAD, part.limit())
    } while (!last)
    return ByteBuffer.wrap(all).order(ByteOrder.LITTLE_ENDIAN)
}

private fun names(answer: ByteBuffer): List<String> {
    // The kind of list twice, and where it is.
    repeat(LIST_HEAD) { answer.getInt() }
    val count = answer.getInt()
    if (answer.getInt() == 0) return emptyList()
    answer.getInt()
    if (count !in 0..answer.remaining() / SHARE_SIZE) throw BufferUnderflowException()
    // First all numbers (name, type, remark), then the texts they stand for.
    val shares = (0 until count).map { Triple(answer.getInt(), answer.getInt(), answer.getInt()) }
    return shares.mapNotNull { (named, type, remarked) ->
        val name = if (named != 0) text(answer) else ""
        if (remarked != 0) text(answer)
        name.takeIf { type and KIND == 0 && type and HIDDEN == 0 && it.isNotEmpty() }
    }
}

private fun text(from: ByteBuffer): String {
    from.getInt()
    from.getInt()
    val length = from.getInt()
    if (length !in 0..from.remaining() / Char.SIZE_BYTES) throw BufferUnderflowException()
    val text = String(CharArray(length) { from.getChar() })
    // Numbers start at multiples of four.
    if (length % 2 != 0) from.getShort()
    return text.trimEnd('\u0000')
}
