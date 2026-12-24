package de.rustymail.app.postfach

import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.ui.Texts
import de.rustymail.core.CoreException
import de.rustymail.core.Event
import de.rustymail.core.RefusedMoves
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Moves and deletes the server refuses: the bar says so and offers „Erneut versuchen“ (#2005). */
class Refusals(
    private val state: MutableStateFlow<PostfachZustand>,
    private val source: KernQuelle,
    private val scope: CoroutineScope,
    private val texts: Texts,
    private val reload: suspend () -> Unit,
) {
    fun take(event: Event) {
        if (event is Event.MoveRefused) state.update { it.copy(refused = event) }
    }

    fun retry(refused: RefusedMoves) {
        shown()
        scope.launch {
            attempt { source.kern().retryMove(refused) }
            attempt { reload() }
        }
    }

    fun shown() = state.update { it.copy(refused = null) }

    private suspend fun attempt(work: suspend () -> Unit) {
        try {
            work()
        } catch (error: CoreException) {
            state.update { it.copy(meldung = texts.coreError(error)) }
        }
    }
}
