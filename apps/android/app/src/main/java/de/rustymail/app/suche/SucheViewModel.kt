package de.rustymail.app.suche

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.ui.Texts
import de.rustymail.core.CoreException
import de.rustymail.core.SearchHit
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class SucheZustand(
    val abfrage: String = "",
    val treffer: List<SearchHit> = emptyList(),
    val sucht: Boolean = false,
    val meldung: String? = null,
    /** Nur auf diesem Gerät gesucht — dann steht der Knopf für den Server da. */
    val nurLokal: Boolean = true,
    /** Die Suche beim Server läuft. */
    val suchtAufDemServer: Boolean = false,
    /** Ordner (Kennungen), in denen der Server nicht suchen konnte. */
    val nichtDurchsucht: List<String> = emptyList(),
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
 * Eingabe von jetzt passt. Beim Server sucht sie nur auf ausdrücklichen
 * Wunsch ([aufDemServerSuchen]) — bei IMAP ist das ein Befehl je Ordner.
 */
class SucheViewModel(
    private val quelle: KernQuelle,
    private val kontoId: String,
    private val texts: Texts,
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(SucheZustand())
    val zustand: StateFlow<SucheZustand> = zustandFluss.asStateFlow()

    private var laufend: Job? = null
    private var beimServer: Job? = null

    fun eingeben(abfrage: String) {
        if (abfrage == zustandFluss.value.abfrage) return
        beimServer?.cancel()
        zustandFluss.update {
            it.copy(abfrage = abfrage, nurLokal = true, suchtAufDemServer = false, nichtDurchsucht = emptyList())
        }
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
                    val ergebnis = quelle.kern().search(kontoId, abfrage, HOECHSTENS)
                    zustandFluss.update {
                        // Inzwischen weitergetippt, oder der Server hat schon
                        // geantwortet: Diese Antwort ist veraltet.
                        if (it.abfrage != ergebnis.query || !it.nurLokal) return@update it
                        it.copy(treffer = ergebnis.hits, sucht = false, meldung = null)
                    }
                } catch (fehler: CoreException) {
                    zustandFluss.update { it.copy(sucht = false, meldung = texts.coreError(fehler)) }
                }
            }
    }

    fun aufDemServerSuchen() {
        val abfrage = zustandFluss.value.abfrage
        if (abfrage.isBlank() || zustandFluss.value.suchtAufDemServer) return
        zustandFluss.update { it.copy(suchtAufDemServer = true, meldung = null) }
        beimServer =
            viewModelScope.launch {
                try {
                    val ergebnis = quelle.kern().searchOnServer(kontoId, abfrage, HOECHSTENS)
                    zustandFluss.update {
                        if (it.abfrage != ergebnis.query) return@update it
                        it.copy(
                            treffer = ergebnis.hits,
                            sucht = false,
                            nurLokal = ergebnis.localOnly,
                            suchtAufDemServer = false,
                            nichtDurchsucht = ergebnis.notSearchedFolders,
                        )
                    }
                } catch (fehler: CoreException) {
                    zustandFluss.update { it.copy(suchtAufDemServer = false, meldung = texts.coreError(fehler)) }
                }
            }
    }

    private companion object {
        const val TIPPPAUSE_MS = 150L
        const val HOECHSTENS = 100u
    }
}
