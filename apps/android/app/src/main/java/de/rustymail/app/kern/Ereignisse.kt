package de.rustymail.app.kern

import de.rustymail.core.Event
import de.rustymail.core.EventListener
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.filterNot
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.flow.receiveAsFlow

/**
 * Was der Kern von sich aus meldet. [hoere] läuft auf einem Thread des Kerns,
 * nie auf dem Hauptthread: Hier wird nur weitergereicht, die Bildschirme
 * sammeln [alle] in ihrem eigenen Takt.
 */
class Ereignisse : EventListener {
    private val fluss =
        MutableSharedFlow<Event>(extraBufferCapacity = PUFFER, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    val alle: SharedFlow<Event> = fluss.asSharedFlow()

    private val failures = Channel<Event>(PUFFER, BufferOverflow.DROP_OLDEST)

    /**
     * For the mailbox screen, which shows failures: they wait until it is
     * there. A delete the server refuses often fails while the app is in the
     * background, and the mail must not come back without a word (#2005).
     */
    val forMailbox: Flow<Event> = merge(alle.filterNot(::isFailure), failures.receiveAsFlow())

    override fun onEvent(event: Event) {
        fluss.tryEmit(event)
        if (isFailure(event)) failures.trySend(event)
    }

    private fun isFailure(event: Event) = event is Event.Failure || event is Event.MoveRefused

    private companion object {
        // Ein Abgleich vieler Ordner meldet in Schüben; verloren gehen darf
        // höchstens das Älteste, und das ist dann ohnehin überholt.
        const val PUFFER = 64
    }
}
