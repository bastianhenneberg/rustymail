package de.rustymail.app.postfach

import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.ui.Texts
import de.rustymail.core.CoreException
import de.rustymail.core.ListFilter
import de.rustymail.core.SortOrder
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
    private val texts: Texts,
    private val lesen: suspend () -> Unit,
) {
    fun filtern(filter: ListFilter) {
        gewaehlt { it.copy(filter = filter) }
        bereich.launch { lesen() }
    }

    fun sortieren(sortierung: SortOrder) {
        val ordnerId = zustandFluss.value.ordnerId ?: return
        gewaehlt { it.copy(sortierung = sortierung) }
        bereich.launch {
            try {
                quelle.kern().setSortOrder(ordnerId, sortierung)
            } catch (fehler: CoreException) {
                zustandFluss.update { it.copy(meldung = texts.coreError(fehler)) }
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
