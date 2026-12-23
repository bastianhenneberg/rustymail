package de.rustymail.app.navigation

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.Postziel
import de.rustymail.app.ui.Texts
import de.rustymail.core.CoreException
import kotlinx.coroutines.launch

/**
 * Welche Bildschirme offen sind. Lebt so lange wie die Activity, Drehungen
 * eingeschlossen; nach dem Ende des Prozesses beginnt es wieder bei [Route.Start].
 */
class AppViewModel(
    private val quelle: KernQuelle,
    private val texts: Texts,
) : ViewModel() {
    val stapel = mutableStateListOf<Route>(Route.Start)

    /**
     * Konto und Eingang, die das Postfach zeigen soll, weil eine
     * Benachrichtigung darauf zeigte; das Postfach nimmt sie ab.
     */
    var eingangWunsch: Postziel? by mutableStateOf(null)
        private set

    /** Ein Ziel, das kam, bevor der Start fertig war. */
    private var wartend: Postziel? = null

    /** Warum der Start nicht weiterkam, oder `null`. */
    var startFehler: String? by mutableStateOf(null)
        private set

    init {
        starten()
    }

    fun starten() {
        startFehler = null
        viewModelScope.launch {
            try {
                val konten = quelle.kern().accounts()
                ersetzen(if (konten.isEmpty()) Route.Einrichten(erstes = true) else Route.Postfach)
                wartend?.let(::postOeffnen)
                wartend = null
            } catch (fehler: CoreException) {
                startFehler = texts.coreError(fehler)
            }
        }
    }

    /**
     * Ein Druck auf eine Benachrichtigung: zurück bis zum Postfach, dessen
     * Eingang zeigen und bei einer einzelnen Nachricht ihr Gespräch öffnen.
     * Ein offener Entwurf sichert sich beim Schließen selbst.
     */
    fun postOeffnen(ziel: Postziel) {
        val postfach = stapel.indexOf(Route.Postfach)
        if (postfach < 0) {
            // Noch beim Start: danach. In der ersten Einrichtung gibt es nichts zu zeigen.
            if (stapel.firstOrNull() == Route.Start) wartend = ziel
            return
        }
        while (stapel.size > postfach + 1) stapel.removeAt(stapel.lastIndex)
        eingangWunsch = ziel
        ziel.threadId?.let { stapel += Route.Gespraech(ziel.ordnerId, it, ziel.betreff) }
    }

    fun eingangGezeigt() {
        eingangWunsch = null
    }

    fun oeffnen(route: Route) {
        stapel += route
    }

    fun zurueck() {
        if (stapel.size > 1) stapel.removeAt(stapel.lastIndex)
    }

    /** Ein Konto ist angelegt: zum Postfach, ohne Weg zurück in die Einrichtung. */
    fun eingerichtet() = ersetzen(Route.Postfach)

    /** Ein Konto ist entfernt: zurück, oder ohne Konto in die Einrichtung. */
    fun kontoEntfernt() {
        viewModelScope.launch {
            try {
                if (quelle.kern().accounts().isEmpty()) {
                    ersetzen(Route.Einrichten(erstes = true))
                } else {
                    zurueck()
                }
            } catch (fehler: CoreException) {
                startFehler = texts.coreError(fehler)
                ersetzen(Route.Start)
            }
        }
    }

    private fun ersetzen(route: Route) {
        stapel.clear()
        stapel += route
    }
}
