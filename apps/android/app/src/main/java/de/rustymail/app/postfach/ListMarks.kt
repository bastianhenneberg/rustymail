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

/** Read, unread and flag for chosen conversations, from the selection bar. */
interface MarkActions {
    fun markRead(
        threadIds: List<String>,
        read: Boolean,
    )

    fun flag(
        threadIds: List<String>,
        flagged: Boolean,
    )
}

/**
 * Read/unread and flag for chosen conversations: the rows change at once, the
 * core does the rest through its queue, then the list reads again. As in
 * Android's mail apps the selection ends with the action.
 */
class ListMarks(
    private val zustandFluss: MutableStateFlow<PostfachZustand>,
    private val quelle: KernQuelle,
    private val bereich: CoroutineScope,
    private val neuLesen: suspend () -> Unit,
) {
    fun markRead(
        threadIds: List<String>,
        read: Boolean,
    ) = mark(threadIds, { it.copy(ungelesen = !read) }) { kern, ordnerId, threadId ->
        kern.gelesenSetzen(ordnerId, threadId, read)
    }

    fun flag(
        threadIds: List<String>,
        flagged: Boolean,
    ) = mark(threadIds, { it.copy(markiert = flagged) }) { kern, ordnerId, threadId ->
        kern.markieren(ordnerId, threadId, flagged)
    }

    private fun mark(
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
