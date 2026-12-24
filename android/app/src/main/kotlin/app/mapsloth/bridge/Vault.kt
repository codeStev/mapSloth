package app.mapsloth.bridge

/** Keeps secrets such as a VTT connection's API key (ADR-0111). Called from any thread. */
interface Vault {
    /** Secret [name], if one is kept. */
    fun get(name: String): String?

    /** Keeps [value] as secret [name], replacing it. */
    fun set(name: String, value: String)

    /** Removes secret [name], if there is one. */
    fun delete(name: String)
}
