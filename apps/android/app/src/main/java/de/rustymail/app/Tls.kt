package de.rustymail.app

import android.content.Context

/**
 * Gibt dem Zertifikatsprüfer im Kern die JVM und den App-Kontext — einmal je
 * Prozess, bevor irgendetwas ins Netz geht. Gegenstück:
 * `Java_de_rustymail_app_Tls_einrichten` in `bindings/mail-ffi`.
 *
 * Ohne das prüft der Kern kein Zertifikat eines echten Servers: Die
 * Verbindung scheitert, und zwar nur auf dem Gerät, nie in einem Test.
 */
object Tls {
    init {
        // Dieselbe Bibliothek, die JNA für die Bindings lädt.
        System.loadLibrary("mail_ffi")
    }

    @JvmStatic
    external fun einrichten(kontext: Context)
}
