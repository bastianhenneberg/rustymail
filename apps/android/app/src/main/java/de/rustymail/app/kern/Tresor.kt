package de.rustymail.app.kern

import de.rustymail.app.R
import de.rustymail.app.ui.Texts
import de.rustymail.core.CoreException
import de.rustymail.core.Keyring
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.ProviderException
import javax.crypto.AEADBadTagException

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
 *
 * Der Keystore scheitert auch vorübergehend: Sind seine wenigen Plätze belegt,
 * verdrängt er einen laufenden Vorgang, und ein einwandfreies Geheimnis ist
 * einmal nicht lesbar (#1942). Deshalb fragt der Tresor ihn nacheinander und
 * nach einem Fehler noch einmal. [melden] bekommt jeden gescheiterten Versuch,
 * [warten] die Pause danach in Millisekunden.
 */
class DateiTresor(
    private val verzeichnis: File,
    private val versiegler: Versiegler,
    /** Die Gründe landen hinter dem Satz des Kerns („Der Speicher … meldet: …“), also liest sie ein Mensch. */
    private val texts: Texts,
    private val melden: (Exception) -> Unit = {},
    private val warten: (Long) -> Unit = Thread::sleep,
) : Keyring {
    override fun read(id: String): String? {
        val datei = datei(id)
        if (!datei.exists()) return null
        return try {
            val versiegelt = datei.readBytes()
            geduldig { versiegler.oeffnen(versiegelt) }.toString(Charsets.UTF_8)
        } catch (fehler: GeneralSecurityException) {
            // Ein Schlüssel, der nicht mehr passt: Das Konto braucht ein neues
            // Passwort, und das sagt die Anmeldung, nicht ein Absturz.
            throw speicherfehler(texts, R.string.keyring_unreadable, fehler)
        } catch (fehler: IOException) {
            throw speicherfehler(texts, R.string.keyring_unreadable, fehler)
        }
    }

    override fun write(
        id: String,
        secret: String,
    ) {
        try {
            verzeichnis.mkdirs()
            val klartext = secret.toByteArray(Charsets.UTF_8)
            ersetzen(texts, datei(id), geduldig { versiegler.versiegeln(klartext) })
        } catch (fehler: GeneralSecurityException) {
            throw speicherfehler(texts, R.string.keyring_not_sealable, fehler)
        } catch (fehler: IOException) {
            throw speicherfehler(texts, R.string.keyring_not_storable, fehler)
        }
    }

    override fun delete(id: String) {
        val datei = datei(id)
        if (datei.exists() && !datei.delete()) throw CoreException.Store(texts.get(R.string.file_not_deletable, datei))
    }

    /**
     * [vorgang] am Keystore, nach einem Fehler mit wachsender Pause noch einmal.
     * Passt der Schlüssel nicht, hilft Warten nicht: Das scheitert sofort.
     */
    private fun geduldig(vorgang: () -> ByteArray): ByteArray {
        for (pause in PAUSEN_MS) {
            try {
                return einzeln(vorgang)
            } catch (fehler: AEADBadTagException) {
                throw fehler
            } catch (fehler: GeneralSecurityException) {
                melden(fehler)
            }
            warten(pause)
        }
        return einzeln(vorgang)
    }

    /**
     * Nie zwei Vorgänge zugleich: Sie nähmen sich gegenseitig die Plätze. Einen
     * vollen Keystore meldet Android als ungeprüfte [ProviderException]; über
     * die Grenze zum Kern käme sie als Absturz.
     */
    @Synchronized
    private fun einzeln(vorgang: () -> ByteArray): ByteArray =
        try {
            vorgang()
        } catch (fehler: ProviderException) {
            throw GeneralSecurityException(fehler)
        }

    /**
     * Die Kennung (`konto:<uuid>:zugang`) als Dateiname, hexadezimal: So
     * entsteht aus jeder Kennung ein gültiger Name und aus zweien nie derselbe.
     */
    private fun datei(kennung: String): File = File(verzeichnis, hex(kennung))

    private companion object {
        /** Zusammen gut anderthalb Sekunden: Länger soll keine Verbindung warten. */
        val PAUSEN_MS = longArrayOf(50, 100, 200, 400, 800)
    }
}

private fun hex(text: String): String = text.toByteArray(Charsets.UTF_8).joinToString("") { "%02x".format(it) }

/**
 * Erst daneben schreiben, dann umbenennen: Bricht es dazwischen ab, bleibt
 * das alte Geheimnis ganz statt eines halben neuen.
 */
private fun ersetzen(
    texts: Texts,
    ziel: File,
    inhalt: ByteArray,
) {
    val neu = File(ziel.parentFile, ziel.name + ".neu") // i18n: keep — file name
    neu.writeBytes(inhalt)
    if (!neu.renameTo(ziel)) throw IOException(texts.get(R.string.file_not_replaceable, ziel))
}

/**
 * Der Fehler für den Kern, die Ursache bleibt daran hängen. Vom Keystore nur
 * die Art: Seine Meldungen sagen dem Menschen nichts.
 */
private fun speicherfehler(
    texts: Texts,
    was: Int,
    ursache: Exception,
): CoreException.Store {
    val einzelheit = if (ursache is IOException) ursache.message else null
    return CoreException.Store(texts.get(was, einzelheit ?: ursache.javaClass.simpleName)).apply { initCause(ursache) }
}
