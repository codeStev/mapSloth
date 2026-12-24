package app.mapsloth.bridge

import uniffi.mapsloth_android.Device
import uniffi.mapsloth_android.DeviceException
import uniffi.mapsloth_android.FileException
import java.io.FileNotFoundException
import java.io.IOException
import java.security.GeneralSecurityException

/** The device as the Rust side reaches it: [vault] and [roots] (ADR-0111), and [files] (ADR-0116). */
internal class SystemDevice(private val vault: Vault, private val roots: Roots, private val files: PackFiles) :
    Device {
    override fun secret(name: String): String? = refusing { vault.get(name) }

    override fun keepSecret(name: String, value: String) = refusing { vault.set(name, value) }

    override fun forgetSecret(name: String) = refusing { vault.delete(name) }

    override fun trustedRoots(): List<ByteArray> = roots.certificates()

    override fun fileSize(address: String): ULong = reading { files.size(address).toULong() }

    override fun readFile(address: String, offset: ULong, length: UInt): ByteArray =
        reading { files.read(address, offset.toLong(), length.toInt()) }

    /** What can't be read, as the library knows it. */
    private fun <T> reading(ask: () -> T): T = try {
        ask()
    } catch (e: FileNotFoundException) {
        throw FileException.Missing().initCause(e)
    } catch (e: IOException) {
        throw FileException.Failed(e.message.orEmpty()).initCause(e)
    }

    /** The Keystore's refusals (a key lost, an entry damaged) as the session's. */
    private fun <T> refusing(ask: () -> T): T = try {
        ask()
    } catch (e: GeneralSecurityException) {
        throw DeviceException.Failed("the device's Keystore refused (${e.javaClass.simpleName})").initCause(e)
    }
}
