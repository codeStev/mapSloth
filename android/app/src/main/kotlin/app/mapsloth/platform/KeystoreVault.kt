package app.mapsloth.platform

import android.content.Context
import android.content.SharedPreferences
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.core.content.edit
import app.mapsloth.bridge.Vault
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

private const val STORE = "AndroidKeyStore"
private const val ALIAS = "mapsloth-secrets"
private const val CIPHER = "AES/GCM/NoPadding"

/** Length of GCM's nonce (bytes) and tag (bits). */
private const val NONCE = 12
private const val TAG_BITS = 128

/**
 * Secrets in the app's own preferences, encrypted with a key that never
 * leaves Android's Keystore (ADR-0111). A secret's name is authenticated
 * with it, so entries can't be swapped.
 */
class KeystoreVault(private val entries: SharedPreferences, private val key: () -> SecretKey) : Vault {
    constructor(context: Context) : this(context.getSharedPreferences("secrets", Context.MODE_PRIVATE), ::deviceKey)

    override fun get(name: String): String? {
        val sealed = Base64.decode(entries.getString(name, null) ?: return null, Base64.NO_WRAP)
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, sealed, 0, NONCE))
        cipher.updateAAD(name.toByteArray())
        return cipher.doFinal(sealed, NONCE, sealed.size - NONCE).decodeToString()
    }

    override fun set(name: String, value: String) {
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        cipher.updateAAD(name.toByteArray())
        val sealed = cipher.iv + cipher.doFinal(value.toByteArray())
        entries.edit { putString(name, Base64.encodeToString(sealed, Base64.NO_WRAP)) }
    }

    override fun delete(name: String) = entries.edit { remove(name) }
}

/** The app's key in Android's Keystore, made the first time. */
private fun deviceKey(): SecretKey {
    val store = KeyStore.getInstance(STORE).apply { load(null) }
    (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
    val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .build()
    return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE).apply { init(spec) }.generateKey()
}
