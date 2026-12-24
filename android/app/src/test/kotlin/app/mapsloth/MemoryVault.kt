package app.mapsloth

import app.mapsloth.bridge.Vault
import java.util.concurrent.ConcurrentHashMap

/** Secrets in memory. */
class MemoryVault : Vault {
    private val secrets = ConcurrentHashMap<String, String>()

    override fun get(name: String): String? = secrets[name]

    override fun set(name: String, value: String) {
        secrets[name] = value
    }

    override fun delete(name: String) {
        secrets.remove(name)
    }
}
