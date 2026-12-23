package de.rustymail.app.postfach

import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import de.rustymail.kern.ThreadZeile
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Seen/unread and flagged for chosen conversations, from the selection bar. */
interface FlagActions {
    fun setSeen(
        threadIds: List<String>,
        seen: Boolean,
    )

    fun setFlagged(
        threadIds: List<String>,
        flagged: Boolean,
    )
}

/**
 * Seen/unread and flagged for chosen conversations: the rows change at once, the
 * core does the rest through its queue, then the list reads again. As in
 * Android's mail apps the selection ends with the action.
 */
class ListFlags(
    private val zustandFluss: MutableStateFlow<PostfachZustand>,
    private val quelle: KernQuelle,
    private val bereich: CoroutineScope,
    private val neuLesen: suspend () -> Unit,
) {
    fun setSeen(
        threadIds: List<String>,
        seen: Boolean,
    ) = change(threadIds, { it.copy(ungelesen = !seen) }) { kern, ordnerId, threadId ->
        kern.gelesenSetzen(ordnerId, threadId, seen)
    }

    fun setFlagged(
        threadIds: List<String>,
        flagged: Boolean,
    ) = change(threadIds, { it.copy(markiert = flagged) }) { kern, ordnerId, threadId ->
        kern.markieren(ordnerId, threadId, flagged)
    }

    private fun change(
        threadIds: List<String>,
        row: (ThreadZeile) -> ThreadZeile,
        call: suspend (KernInterface, String, String) -> Unit,
    ) {
        val ordnerId = zustandFluss.value.ordnerId ?: return
        if (threadIds.isEmpty()) return
        val chosen = threadIds.toSet()
        zustandFluss.update { jetzt ->
            jetzt.copy(
                zeilen = jetzt.zeilen.map { if (it.threadId in chosen) row(it) else it },
                auswahl = emptySet(),
            )
        }
        bereich.launch {
            try {
                val kern = quelle.kern()
                threadIds.forEach { call(kern, ordnerId, it) }
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(meldung = fehler.alsMeldung()) }
            }
            try {
                neuLesen()
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(meldung = fehler.alsMeldung()) }
            }
        }
    }
}
