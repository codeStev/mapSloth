package app.mapsloth.platform

import app.mapsloth.bridge.Roots
import java.security.KeyStore

/** Android's certificate list: the system's, and those the user installed (e.g. for a relay at home). */
class SystemRoots : Roots {
    override fun certificates(): List<ByteArray> {
        val store = KeyStore.getInstance("AndroidCAStore").apply { load(null) }
        return store.aliases().toList().mapNotNull { store.getCertificate(it)?.encoded }
    }
}
