package de.rustymail.app.push

import android.util.Base64
import android.util.Log
import de.rustymail.app.RustyMailApplication
import de.rustymail.core.PushTarget
import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage
import org.unifiedpush.android.connector.keys.DefaultKeyManager
import java.security.GeneralSecurityException

/**
 * Where the distributor hands over what it has for this app, also while the
 * app is closed. Every account is an "instance" of its own. Not exported: the
 * connector library starts it. Network and database wait for [PushJobs];
 * Android may end this service after a few seconds.
 */
class PushReceiver : PushService() {
    private val pushes get() = (application as RustyMailApplication).graph.pushes

    override fun onNewEndpoint(
        endpoint: PushEndpoint,
        instance: String,
    ) {
        // Without keys the server could not encrypt: as good as no address.
        val keys = endpoint.pubKeySet ?: return
        PushJobs.subscribe(this, instance, PushTarget(endpoint.url, keys.pubKey, keys.auth))
    }

    /**
     * The mail server encrypts for this phone (RFC 8291), and the connector
     * opens it. What it could not open came from someone else who knows the
     * address.
     */
    override fun onMessage(
        message: PushMessage,
        instance: String,
    ) {
        val content = if (message.decrypted) message.content else openBase64(instance, message.content)
        if (content != null) {
            PushJobs.received(this, instance, content)
        } else {
            Log.w("RustyMail", "Push message not encrypted for this phone, ignored")
        }
    }

    /**
     * Stalwart before 0.16.14 sends the encrypted message as base64 text
     * although it calls it `aes128gcm`. It is opened with the same keys, so
     * nothing unencrypted gets through here.
     */
    private fun openBase64(
        instance: String,
        text: ByteArray,
    ): ByteArray? =
        try {
            DefaultKeyManager(this).decrypt(instance, Base64.decode(text, Base64.URL_SAFE))
        } catch (_: IllegalArgumentException) {
            null
        } catch (_: GeneralSecurityException) {
            null
        }

    override fun onRegistrationFailed(
        reason: FailedReason,
        instance: String,
    ) {
        Log.w("RustyMail", "Push registration failed: $reason")
        // Without network the next refresh tries again by itself.
        if (reason != FailedReason.NETWORK) pushes.refused()
    }

    override fun onUnregistered(instance: String) = pushes.lost(instance)
}
