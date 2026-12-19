package de.rustymail.app.aktualisierung

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

/**
 * Sieht nach, ob es eine neuere Fassung der App gibt als die laufende ([app],
 * ihr `versionName`). Ein Bau ohne Release-Nummer (Entwicklung, Testserver)
 * fragt nie. Fehler bleiben still: Der Hinweis ist ein Angebot, keine Aufgabe.
 */
class Aktualisierung(
    app: String,
    private val bereich: CoroutineScope,
    private val uhr: () -> Long,
    private val abruf: suspend () -> String?,
) {
    private val laufende = Fassung.lesen(app)
    private val fluss = MutableStateFlow<Fassung?>(null)

    /** Die neuere Fassung, oder `null`, solange keine sicher bekannt ist. */
    val neuere: StateFlow<Fassung?> = fluss.asStateFlow()

    private var gefragtUm: Long? = null
    private var lauf: Job? = null

    /**
     * Bei jedem Nach-vorn-Kommen zu rufen: fragt beim Start und danach
     * höchstens alle sechs Stunden. Ohne Netz zählt die Frage nicht.
     */
    fun nachsehen() {
        if (laufende == null || lauf?.isActive == true) return
        if (gefragtUm?.let { uhr() - it < ABSTAND_MS } == true) return
        lauf =
            bereich.launch {
                try {
                    val antwort = abruf()
                    gefragtUm = uhr()
                    // Eine Absage des Servers lässt einen schon gezeigten Hinweis stehen.
                    if (antwort != null) fluss.value = neuesteFassung(antwort)?.takeIf { it > laufende }
                } catch (_: IOException) {
                    // Beim nächsten Nach-vorn-Kommen wieder.
                }
            }
    }

    private companion object {
        const val ABSTAND_MS = 6 * 60 * 60 * 1000L
    }
}

// Die neuesten zwanzig genügen: So viele Desktop-Releases müssten sonst seit dem letzten der App liegen.
private const val LISTE = "https://api.github.com/repos/bastianhenneberg/rustymail/releases?per_page=20"
private const val FRIST_MS = 10_000

/**
 * Die Release-Liste von GitHub, ohne Anmeldung; `null`, wenn der Server sie
 * nicht gibt. Der `User-Agent` ist gesetzt, weil Android sonst Gerätemodell
 * und Systemfassung mitschickt.
 */
suspend fun releaseListe(io: CoroutineDispatcher): String? =
    withContext(io) {
        val verbindung = URL(LISTE).openConnection() as HttpURLConnection
        try {
            verbindung.connectTimeout = FRIST_MS
            verbindung.readTimeout = FRIST_MS
            verbindung.instanceFollowRedirects = false
            verbindung.setRequestProperty("User-Agent", "RustyMail")
            verbindung.setRequestProperty("Accept", "application/vnd.github+json")
            if (verbindung.responseCode == HttpURLConnection.HTTP_OK) {
                verbindung.inputStream.bufferedReader().use { it.readText() }
            } else {
                null
            }
        } finally {
            verbindung.disconnect()
        }
    }
