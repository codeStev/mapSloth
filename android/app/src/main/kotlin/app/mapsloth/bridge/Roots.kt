package app.mapsloth.bridge

/** The certificates the device trusts (ADR-0111). Called from any thread. */
fun interface Roots {
    /** Each certificate, DER encoded. */
    fun certificates(): List<ByteArray>
}
