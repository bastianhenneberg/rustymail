package de.rustymail.app.lesen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.Quittung
import de.rustymail.app.kern.Ziel
import de.rustymail.app.kern.alsMeldung
import de.rustymail.app.kern.quittung
import de.rustymail.app.kern.umziehen
import de.rustymail.app.ui.wannLesbar
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import de.rustymail.kern.NachrichtAnsicht
import de.rustymail.kern.OrdnerAnsicht
import de.rustymail.kern.ordnerAnzeigename
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import java.time.Instant
import java.time.ZonedDateTime

data class GespraechZustand(
    val nachrichten: List<NachrichtAnsicht> = emptyList(),
    val laedt: Boolean = true,
    val markiert: Boolean = false,
    val meldung: String? = null,
    /** Archiviert oder gelöscht: Die Oberfläche geht zurück. */
    val weg: Boolean = false,
    /** Wohin es verschoben werden kann — erst geholt, wenn jemand fragt. */
    val ordner: List<OrdnerAnsicht> = emptyList(),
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
    /** Das Rückgängig zeigt das Postfach: Dieser Bildschirm geht nach dem Umzug zu. */
    private val melden: (Quittung) -> Unit = {},
    private val anzeigename: (OrdnerAnsicht) -> String = { ordnerAnzeigename(it.rolle, it.beschriftung) },
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(GespraechZustand(markiert = markiert))
    val zustand: StateFlow<GespraechZustand> = zustandFluss.asStateFlow()

    val bilder = Mailbilder(quelle)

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

    fun archivieren() = umziehen { it.umziehen(ordnerId, listOf(threadId), Ziel.ARCHIV) }

    fun loeschen() = umziehen { it.umziehen(ordnerId, listOf(threadId), Ziel.PAPIERKORB) }

    fun schlummern(bis: Long) =
        umziehen { kern ->
            val jetzt = ZonedDateTime.now()
            val wann = wannLesbar(Instant.ofEpochMilli(bis).atZone(jetzt.zone), jetzt)
            quittung(kern.schlummern(ordnerId, listOf(threadId), bis), "schlummert bis $wann")
        }

    /** Die Ordner für „Verschieben nach", mit den Namen wie in der Schublade. */
    fun ordnerHolen() {
        viewModelScope.launch {
            versuchen {
                val ordner =
                    quelle
                        .kern()
                        .ordner(ordnerId.substringBefore('/'))
                        .filter { it.id != ordnerId }
                        .map { it.copy(beschriftung = anzeigename(it)) }
                zustandFluss.update { it.copy(ordner = ordner) }
            }
        }
    }

    fun verschieben(nachOrdnerId: String) {
        val name =
            zustandFluss.value.ordner
                .firstOrNull { it.id == nachOrdnerId }
                ?.beschriftung ?: "anderswo"
        umziehen {
            quittung(it.gespraecheVerschieben(ordnerId, listOf(threadId), nachOrdnerId), "verschoben nach $name")
        }
    }

    private fun umziehen(umzug: suspend (KernInterface) -> Quittung) {
        viewModelScope.launch {
            versuchen {
                melden(umzug(quelle.kern()))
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
