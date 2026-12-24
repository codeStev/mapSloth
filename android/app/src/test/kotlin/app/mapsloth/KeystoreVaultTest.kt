package app.mapsloth

import android.content.Context
import android.content.SharedPreferences
import androidx.core.content.edit
import androidx.test.core.app.ApplicationProvider
import app.mapsloth.platform.KeystoreVault
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import javax.crypto.AEADBadTagException
import javax.crypto.KeyGenerator

/** Secrets at rest (Robolectric has no Keystore, so the key is made here). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class KeystoreVaultTest {
    private lateinit var entries: SharedPreferences
    private lateinit var vault: KeystoreVault

    @Before
    fun start() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        entries = context.getSharedPreferences("secrets", Context.MODE_PRIVATE)
        val key = KeyGenerator.getInstance("AES").generateKey()
        vault = KeystoreVault(entries) { key }
    }

    @Test
    fun aSecretComesBackAndIsNeverStoredPlainly() {
        assertNull(vault.get("foundry-key"))
        vault.set("foundry-key", "geheim")
        assertEquals("geheim", vault.get("foundry-key"))
        assertFalse(entries.all.values.any { "geheim" in it.toString() })
        val first = entries.getString("foundry-key", null)
        vault.set("foundry-key", "geheim")
        assertNotEquals("a new nonce each time", first, entries.getString("foundry-key", null))
        vault.delete("foundry-key")
        assertNull(vault.get("foundry-key"))
    }

    @Test
    fun anEntryMovedToAnotherNameIsRefused() {
        vault.set("a", "geheim")
        entries.edit { putString("b", entries.getString("a", null)) }
        assertThrows(AEADBadTagException::class.java) { vault.get("b") }
    }
}
