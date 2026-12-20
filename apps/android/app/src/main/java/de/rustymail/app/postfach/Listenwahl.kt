package de.rustymail.app.postfach

import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.kern.Fehler
import de.rustymail.kern.Listenfilter
import de.rustymail.kern.Sortierung
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * Filter und Sortierung der Gesprächsliste (#11664). Gerechnet und gemerkt
 * wird im Kern; [lesen] holt danach die Liste von vorn.
 */
class Listenwahl(
    private val zustandFluss: MutableStateFlow<PostfachZustand>,
    private val quelle: KernQuelle,
    private val bereich: CoroutineScope,
    private val lesen: suspend () -> Unit,
) {
    fun filtern(filter: Listenfilter) {
        gewaehlt { it.copy(filter = filter) }
        bereich.launch { lesen() }
    }

    fun sortieren(sortierung: Sortierung) {
        val ordnerId = zustandFluss.value.ordnerId ?: return
        gewaehlt { it.copy(sortierung = sortierung) }
        bereich.launch {
            try {
                quelle.kern().sortierungSetzen(ordnerId, sortierung)
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(meldung = fehler.alsMeldung()) }
            }
            // Auch wenn das Merken scheiterte: Dann zeigt sie wieder, was gilt.
            lesen()
        }
    }

    /** Die alte Marke gehört zur alten Liste; bis die neue da ist, wird nicht geblättert. */
    private fun gewaehlt(wahl: (PostfachZustand) -> PostfachZustand) =
        zustandFluss.update {
            wahl(it).copy(
                weitereMarke = null,
                auswahl = emptySet(),
                nachschub = Nachschub.Wartet,
                geblaettert = false,
                listenstand = it.listenstand + 1,
            )
        }
}
