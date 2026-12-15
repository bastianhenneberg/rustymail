package de.rustymail.app.lesen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.kern.Fehler
import de.rustymail.kern.NachrichtAnsicht
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class GespraechZustand(
    val nachrichten: List<NachrichtAnsicht> = emptyList(),
    val laedt: Boolean = true,
    val markiert: Boolean = false,
    val meldung: String? = null,
    /** Archiviert oder gelöscht: Die Oberfläche geht zurück. */
    val weg: Boolean = false,
)

/**
 * Ein Gespräch, älteste Nachricht zuerst. Beim Öffnen gilt es als gelesen —
 * erst nachdem es da ist, nicht schon beim Antippen: Scheitert das Laden,
 * bleibt es ungelesen.
 */
class GespraechViewModel(
    private val quelle: KernQuelle,
    private val ordnerId: String,
    private val threadId: String,
    markiert: Boolean = false,
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(GespraechZustand(markiert = markiert))
    val zustand: StateFlow<GespraechZustand> = zustandFluss.asStateFlow()

    init {
        viewModelScope.launch {
            versuchen {
                val kern = quelle.kern()
                val nachrichten = kern.gespraech(ordnerId, threadId)
                zustandFluss.update { it.copy(nachrichten = nachrichten, laedt = false) }
                if (nachrichten.any { it.ungelesen }) kern.gelesenSetzen(ordnerId, threadId, true)
            }
        }
    }

    fun markieren() {
        val neu = !zustandFluss.value.markiert
        viewModelScope.launch {
            versuchen {
                quelle.kern().markieren(ordnerId, threadId, neu)
                zustandFluss.update { it.copy(markiert = neu) }
            }
        }
    }

    fun ungelesen() {
        viewModelScope.launch {
            versuchen {
                quelle.kern().gelesenSetzen(ordnerId, threadId, false)
                zustandFluss.update { it.copy(weg = true) }
            }
        }
    }

    fun archivieren() {
        viewModelScope.launch {
            versuchen {
                quelle.kern().archivieren(ordnerId, threadId)
                zustandFluss.update { it.copy(weg = true) }
            }
        }
    }

    fun loeschen() {
        viewModelScope.launch {
            versuchen {
                quelle.kern().loeschen(ordnerId, threadId)
                zustandFluss.update { it.copy(weg = true) }
            }
        }
    }

    fun meldungGezeigt() = zustandFluss.update { it.copy(meldung = null) }

    private suspend fun versuchen(arbeit: suspend () -> Unit) {
        try {
            arbeit()
        } catch (fehler: Fehler) {
            zustandFluss.update { it.copy(meldung = fehler.alsMeldung(), laedt = false) }
        }
    }
}
