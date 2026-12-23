package de.rustymail.app.aktualisierung

import de.rustymail.app.R
import de.rustymail.app.ui.Texts
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.io.FileDescriptor
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

/** Warum es mit der neuen Fassung nicht weiterging, so wie es auf dem Bildschirm steht. */
class Aktualisierungsfehler(
    override val message: String,
    ursache: Throwable? = null,
) : IOException(message, ursache)

/**
 * Lädt das APK eines Releases nach [ordner]. Der Ordner gehört nur diesem
 * Zweck: Er wird vor jedem Laden geleert, und ein halber Download bleibt nie
 * liegen. [reservieren] hält den Platz für die Datei frei oder scheitert.
 */
class ApkLaden(
    private val ordner: File,
    private val io: CoroutineDispatcher,
    private val reservieren: (FileDescriptor, Long) -> Unit,
    private val texts: Texts,
    private val oeffnen: (URL) -> HttpURLConnection = { it.openConnection() as HttpURLConnection },
) {
    /** Meldet den Stand in Prozent. Scheitert nur mit [Aktualisierungsfehler]. */
    suspend fun laden(
        adresse: String,
        fortschritt: (Int) -> Unit,
    ): File =
        withContext(io) {
            ordner.deleteRecursively()
            ordner.mkdirs()
            val ziel = File(ordner, "fassung.apk")
            var fertig = false
            try {
                holen(URL(adresse), ziel, fortschritt)
                fertig = true
                ziel
            } catch (fehler: Aktualisierungsfehler) {
                throw fehler
            } catch (fehler: IOException) {
                // „Abbrechen“ trennt die Verbindung; das ist kein Netzfehler. Ist die App
                // hinten, nimmt Android ihr nach Sekunden das Netz (gemessen mit Android 16).
                ensureActive()
                throw Aktualisierungsfehler(texts.get(R.string.update_download_interrupted), fehler)
            } finally {
                if (!fertig) ziel.delete()
            }
        }

    /** Folgt den Weiterleitungen selbst: Jeder Sprung muss bei GitHub bleiben. */
    private suspend fun holen(
        start: URL,
        ziel: File,
        fortschritt: (Int) -> Unit,
    ) {
        var adresse: URL? = start
        var spruenge = 0
        while (adresse != null) {
            if (!beiGitHub(adresse) || spruenge++ > SPRUENGE) {
                throw Aktualisierungsfehler(texts.get(R.string.update_download_not_github))
            }
            adresse = abrufen(adresse, ziel, fortschritt)
        }
    }

    /** Lädt nach [ziel] oder nennt die Adresse, zu der die Antwort weiterleitet. */
    private suspend fun abrufen(
        adresse: URL,
        ziel: File,
        fortschritt: (Int) -> Unit,
    ): URL? {
        val verbindung = oeffnen(adresse)
        return coroutineScope {
            // Ein hängendes Lesen endet erst, wenn jemand die Verbindung trennt.
            val trenner =
                launch {
                    try {
                        awaitCancellation()
                    } finally {
                        verbindung.disconnect()
                    }
                }
            try {
                antwort(verbindung, adresse, ziel, fortschritt)
            } finally {
                trenner.cancel()
            }
        }
    }

    private fun CoroutineScope.antwort(
        verbindung: HttpURLConnection,
        adresse: URL,
        ziel: File,
        fortschritt: (Int) -> Unit,
    ): URL? {
        verbindung.connectTimeout = FRIST_MS
        verbindung.readTimeout = FRIST_MS
        verbindung.instanceFollowRedirects = false
        // Wie bei der Release-Liste: Androids Vorgabe nennt das Gerätemodell.
        verbindung.setRequestProperty("User-Agent", "RustyMail")
        // Gepackt nennte Android keine Länge.
        verbindung.setRequestProperty("Accept-Encoding", "identity")
        val code = verbindung.responseCode
        val weiter = verbindung.getHeaderField("Location")
        return when {
            code == HttpURLConnection.HTTP_OK -> {
                speichern(verbindung, ziel, fortschritt)
                null
            }

            code in WEITERLEITUNG && weiter != null -> {
                URL(adresse, weiter)
            }

            else -> {
                throw Aktualisierungsfehler(texts.get(R.string.update_github_error, code))
            }
        }
    }

    private fun CoroutineScope.speichern(
        verbindung: HttpURLConnection,
        ziel: File,
        fortschritt: (Int) -> Unit,
    ) {
        val laenge = verbindung.contentLengthLong
        if (laenge <= 0) throw IOException("Antwort ohne Länge") // i18n: keep — never shown, becomes the interruption
        var geladen = 0L
        verbindung.inputStream.use { quelle ->
            ziel.outputStream().use { senke ->
                platzHalten(senke.fd, laenge)
                val stueck = ByteArray(STUECK)
                while (true) {
                    val gelesen = quelle.read(stueck)
                    if (gelesen < 0) break
                    ensureActive()
                    senke.write(stueck, 0, gelesen)
                    geladen += gelesen
                    fortschritt((geladen * HUNDERT / laenge).toInt())
                }
            }
        }
        if (geladen != laenge) throw IOException("$geladen von $laenge Bytes") // i18n: keep — never shown, as above
    }

    private fun platzHalten(
        datei: FileDescriptor,
        laenge: Long,
    ) = try {
        reservieren(datei, laenge)
    } catch (fehler: IOException) {
        throw Aktualisierungsfehler(texts.get(R.string.update_not_enough_space), fehler)
    }

    private companion object {
        const val FRIST_MS = 15_000
        const val STUECK = 64 * 1024
        const val HUNDERT = 100
        const val SPRUENGE = 3
        val WEITERLEITUNG = setOf(301, 302, 303, 307, 308)

        /** github.com leitet auf release-assets um (gemessen 19.12.2026), früher auf objects. */
        val RECHNER =
            setOf("github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com")

        fun beiGitHub(adresse: URL) = adresse.protocol == "https" && adresse.host in RECHNER
    }
}
