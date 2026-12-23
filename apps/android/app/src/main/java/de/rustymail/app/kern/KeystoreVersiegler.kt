package de.rustymail.app.kern

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import java.security.GeneralSecurityException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * AES-GCM mit einem Schlüssel, der den Android Keystore nie verlässt.
 * Versiegelt ist `iv || geheimtext`; den IV vergibt der Keystore je Vorgang neu.
 */
class KeystoreVersiegler : Versiegler {
    override fun versiegeln(klartext: ByteArray): ByteArray {
        val chiffre = Cipher.getInstance(VERFAHREN)
        chiffre.init(Cipher.ENCRYPT_MODE, schluessel())
        return chiffre.iv + chiffre.doFinal(klartext)
    }

    override fun oeffnen(versiegelt: ByteArray): ByteArray {
        val schluessel = vorhandenerSchluessel() ?: throw GeneralSecurityException(KEIN_SCHLUESSEL)
        // i18n: keep-start — for the log, never shown
        if (versiegelt.size <= IV_BYTES) throw GeneralSecurityException("zu kurz")
        // i18n: keep-end
        val chiffre = Cipher.getInstance(VERFAHREN)
        chiffre.init(Cipher.DECRYPT_MODE, schluessel, GCMParameterSpec(TAG_BITS, versiegelt, 0, IV_BYTES))
        return chiffre.doFinal(versiegelt, IV_BYTES, versiegelt.size - IV_BYTES)
    }

    private fun keystore(): KeyStore = KeyStore.getInstance(KEYSTORE).apply { load(null) }

    private fun vorhandenerSchluessel(): SecretKey? = keystore().getKey(ALIAS, null) as? SecretKey

    @Synchronized
    private fun schluessel(): SecretKey =
        vorhandenerSchluessel() ?: try {
            erzeugen(strongBox = true)
        } catch (_: StrongBoxUnavailableException) {
            erzeugen(strongBox = false)
        }

    private fun erzeugen(strongBox: Boolean): SecretKey {
        val vorgabe =
            KeyGenParameterSpec
                .Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(SCHLUESSEL_BITS)
                .setIsStrongBoxBacked(strongBox)
                .build()
        return KeyGenerator
            .getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
            .apply { init(vorgabe) }
            .generateKey()
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"

        // Nie angezeigt: Der Tresor nennt vom Keystore nur die Art des Fehlers.
        const val KEIN_SCHLUESSEL = "kein Schlüssel im Keystore" // i18n: keep — never shown, only the class is
        const val ALIAS = "rustymail-tresor"
        const val VERFAHREN = "AES/GCM/NoPadding"
        const val SCHLUESSEL_BITS = 256
        const val IV_BYTES = 12
        const val TAG_BITS = 128
    }
}
