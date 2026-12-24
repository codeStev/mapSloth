package app.mapsloth.bridge

import uniffi.mapsloth_android.Device
import uniffi.mapsloth_android.DeviceException
import java.security.GeneralSecurityException

/** The device as the Rust side reaches it: [vault] and [roots] (ADR-0111). */
internal class SystemDevice(private val vault: Vault, private val roots: Roots) : Device {
    override fun secret(name: String): String? = refusing { vault.get(name) }

    override fun keepSecret(name: String, value: String) = refusing { vault.set(name, value) }

    override fun forgetSecret(name: String) = refusing { vault.delete(name) }

    override fun trustedRoots(): List<ByteArray> = roots.certificates()

    /** The Keystore's refusals (a key lost, an entry damaged) as the session's. */
    private fun <T> refusing(ask: () -> T): T = try {
        ask()
    } catch (e: GeneralSecurityException) {
        throw DeviceException.Failed("the device's Keystore refused (${e.javaClass.simpleName})").initCause(e)
    }
}
