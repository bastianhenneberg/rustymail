package de.rustymail.app.suche

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.kern.Fehler
import de.rustymail.kern.Suchtreffer
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class SucheZustand(
    val abfrage: String = "",
    val treffer: List<Suchtreffer> = emptyList(),
    val sucht: Boolean = false,
    val meldung: String? = null,
) {
    /** Gesucht, ohne Fehler, und nichts da — nicht: noch nichts eingegeben. */
    val nichtsGefunden: Boolean
        get() {
            val beendet = !sucht && meldung == null
            return beendet && abfrage.isNotBlank() && treffer.isEmpty()
        }
}

/**
 * Sucht im eigenen Bestand eines Kontos, während getippt wird. Antworten
 * kommen in beliebiger Reihenfolge zurück; gezeigt wird nur die, die zur
 * Eingabe von jetzt passt.
 */
class SucheViewModel(
    private val quelle: KernQuelle,
    private val kontoId: String,
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(SucheZustand())
    val zustand: StateFlow<SucheZustand> = zustandFluss.asStateFlow()

    private var laufend: Job? = null

    fun eingeben(abfrage: String) {
        zustandFluss.update { it.copy(abfrage = abfrage) }
        laufend?.cancel()
        if (abfrage.isBlank()) {
            zustandFluss.update { it.copy(treffer = emptyList(), sucht = false) }
            return
        }
        laufend =
            viewModelScope.launch {
                delay(TIPPPAUSE_MS)
                zustandFluss.update { it.copy(sucht = true) }
                try {
                    val ergebnis = quelle.kern().suchen(kontoId, abfrage, HOECHSTENS)
                    zustandFluss.update {
                        // Inzwischen weitergetippt: Diese Antwort ist veraltet.
                        if (it.abfrage != ergebnis.abfrage) return@update it
                        it.copy(treffer = ergebnis.treffer, sucht = false, meldung = null)
                    }
                } catch (fehler: Fehler) {
                    zustandFluss.update { it.copy(sucht = false, meldung = fehler.alsMeldung()) }
                }
            }
    }

    private companion object {
        const val TIPPPAUSE_MS = 150L
        const val HOECHSTENS = 100u
    }
}
