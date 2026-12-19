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
import de.rustymail.kern.Ereignis
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import de.rustymail.kern.NachrichtAnsicht
import de.rustymail.kern.OrdnerAnsicht
import de.rustymail.kern.ordnerAnzeigename
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.emptyFlow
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
    /** Was davon offen steht. */
    val stapel: Stapel = Stapel.anfangs(nachrichten),
    /** Die gekürzten Fassungen, je Nachricht ([Fassungen]). */
    val fassungen: Map<String, Fassungen> = emptyMap(),
)

/** Welches Gespräch, und ob es beim Öffnen markiert war. */
data class Gespraechsort(
    val ordnerId: String,
    val threadId: String,
    val markiert: Boolean = false,
) {
    val kontoId: String get() = ordnerId.substringBefore('/')
}

/**
 * Ein Gespräch, älteste Nachricht zuerst. Beim Öffnen gilt es als gelesen —
 * erst nachdem es da ist, nicht schon beim Antippen: Scheitert das Laden,
 * bleibt es ungelesen.
 *
 * Solange es offen ist, zieht es nach: Was ein Abgleich bringt, kommt
 * zugeklappt dazu, vor allem die eigenen Antworten aus „Gesendet“.
 */
class GespraechViewModel(
    private val quelle: KernQuelle,
    private val ort: Gespraechsort,
    ereignisse: Flow<Ereignis> = emptyFlow(),
    /** Das Rückgängig zeigt das Postfach: Dieser Bildschirm geht nach dem Umzug zu. */
    private val melden: (Quittung) -> Unit = {},
    private val anzeigename: (OrdnerAnsicht) -> String = { ordnerAnzeigename(it.rolle, it.beschriftung) },
    falter: Falter = KernFalter(),
) : ViewModel() {
    private val ordnerId = ort.ordnerId
    private val threadId = ort.threadId
    private val zustandFluss = MutableStateFlow(GespraechZustand(markiert = ort.markiert))
    val zustand: StateFlow<GespraechZustand> = zustandFluss.asStateFlow()

    val bilder = Mailbilder(quelle, viewModelScope) { text -> zustandFluss.update { it.copy(meldung = text) } }

    /** Laden, nachziehen, auf- und zuklappen. */
    val lesestand = Lesestand(zustandFluss, quelle, ort, falter, bilder, viewModelScope)

    init {
        // Zuerst zuhören: Was während des Ladens kommt, zieht danach nach.
        viewModelScope.launch { lesestand.zuhoeren(ereignisse) }
        viewModelScope.launch { versuchen { lesestand.laden() } }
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
                        .ordner(ort.kontoId)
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
