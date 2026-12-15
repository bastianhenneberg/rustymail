package de.rustymail.app.kern

import de.rustymail.kern.Fehler
import de.rustymail.kern.Tresor
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException

/**
 * Was ein Geheimnis verschliesst und wieder öffnet. Auf dem Gerät der
 * Keystore ([KeystoreVersiegler]), in den Tests eine Attrappe: Robolectric
 * kennt den AndroidKeyStore nicht.
 */
interface Versiegler {
    fun versiegeln(klartext: ByteArray): ByteArray

    /** Wirft [GeneralSecurityException], wenn [versiegelt] nicht zum Schlüssel passt. */
    fun oeffnen(versiegelt: ByteArray): ByteArray
}

/**
 * Der Tresor des Kerns auf Android: je Kennung eine Datei in [verzeichnis],
 * deren Inhalt nur der Schlüssel im Keystore öffnet. Nicht
 * EncryptedSharedPreferences — das ist abgekündigt.
 *
 * [verzeichnis] gehört nach `noBackupFilesDir`, und das Manifest schliesst
 * Sicherung und Umzug aus: Der Schlüssel reist nicht mit, eine kopierte Datei
 * wäre anderswo nur Rauschen.
 *
 * Der Kern ruft diese Methoden auf seinen eigenen Threads, nie auf dem
 * Hauptthread — der Keystore darf hier dauern.
 */
class DateiTresor(
    private val verzeichnis: File,
    private val versiegler: Versiegler,
) : Tresor {
    override fun lies(kennung: String): String? {
        val datei = datei(kennung)
        if (!datei.exists()) return null
        return try {
            versiegler.oeffnen(datei.readBytes()).toString(Charsets.UTF_8)
        } catch (fehler: GeneralSecurityException) {
            // Ein Schlüssel, der nicht mehr passt: Das Konto braucht ein neues
            // Passwort, und das sagt die Anmeldung, nicht ein Absturz.
            throw speicherfehler("Zugangsdaten nicht lesbar", fehler)
        } catch (fehler: IOException) {
            throw speicherfehler("Zugangsdaten nicht lesbar", fehler)
        }
    }

    override fun schreib(
        kennung: String,
        geheimnis: String,
    ) {
        try {
            verzeichnis.mkdirs()
            ersetzen(datei(kennung), versiegler.versiegeln(geheimnis.toByteArray(Charsets.UTF_8)))
        } catch (fehler: GeneralSecurityException) {
            throw speicherfehler("Zugangsdaten nicht verschliessbar", fehler)
        } catch (fehler: IOException) {
            throw speicherfehler("Zugangsdaten nicht speicherbar", fehler)
        }
    }

    override fun loesche(kennung: String) {
        val datei = datei(kennung)
        if (datei.exists() && !datei.delete()) throw Fehler.Speicher("$datei nicht löschbar")
    }

    /**
     * Die Kennung (`konto:<uuid>:zugang`) als Dateiname, hexadezimal: So
     * entsteht aus jeder Kennung ein gültiger Name und aus zweien nie derselbe.
     */
    private fun datei(kennung: String): File = File(verzeichnis, hex(kennung))
}

private fun hex(text: String): String = text.toByteArray(Charsets.UTF_8).joinToString("") { "%02x".format(it) }

/**
 * Erst daneben schreiben, dann umbenennen: Bricht es dazwischen ab, bleibt
 * das alte Geheimnis ganz statt eines halben neuen.
 */
private fun ersetzen(
    ziel: File,
    inhalt: ByteArray,
) {
    val neu = File(ziel.parentFile, ziel.name + ".neu")
    neu.writeBytes(inhalt)
    if (!neu.renameTo(ziel)) throw IOException("$ziel nicht ersetzbar")
}

/**
 * Der Fehler für den Kern, die Ursache bleibt daran hängen. Vom Keystore nur
 * die Art: Seine Meldungen sagen dem Menschen nichts.
 */
private fun speicherfehler(
    was: String,
    ursache: Exception,
): Fehler.Speicher {
    val einzelheit = if (ursache is IOException) ursache.message else null
    return Fehler.Speicher("$was: ${einzelheit ?: ursache.javaClass.simpleName}").apply { initCause(ursache) }
}
