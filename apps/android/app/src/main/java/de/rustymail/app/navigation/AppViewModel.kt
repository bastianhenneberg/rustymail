package de.rustymail.app.navigation

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.kern.Fehler
import kotlinx.coroutines.launch

/**
 * Welche Bildschirme offen sind. Lebt so lange wie die Activity, Drehungen
 * eingeschlossen; nach dem Ende des Prozesses beginnt es wieder bei [Route.Start].
 */
class AppViewModel(
    private val quelle: KernQuelle,
) : ViewModel() {
    val stapel = mutableStateListOf<Route>(Route.Start)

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
                val konten = quelle.kern().konten()
                ersetzen(if (konten.isEmpty()) Route.Einrichten(erstes = true) else Route.Postfach)
            } catch (fehler: Fehler) {
                startFehler = fehler.alsMeldung()
            }
        }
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
                if (quelle.kern().konten().isEmpty()) {
                    ersetzen(Route.Einrichten(erstes = true))
                } else {
                    zurueck()
                }
            } catch (fehler: Fehler) {
                startFehler = fehler.alsMeldung()
                ersetzen(Route.Start)
            }
        }
    }

    private fun ersetzen(route: Route) {
        stapel.clear()
        stapel += route
    }
}
