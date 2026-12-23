package de.rustymail.app.kern

import de.rustymail.core.Event
import de.rustymail.core.EventListener
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow

/**
 * Was der Kern von sich aus meldet. [hoere] läuft auf einem Thread des Kerns,
 * nie auf dem Hauptthread: Hier wird nur weitergereicht, die Bildschirme
 * sammeln [alle] in ihrem eigenen Takt.
 */
class Ereignisse : EventListener {
    private val fluss =
        MutableSharedFlow<Event>(extraBufferCapacity = PUFFER, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    val alle: SharedFlow<Event> = fluss.asSharedFlow()

    override fun onEvent(event: Event) {
        fluss.tryEmit(event)
    }

    private companion object {
        // Ein Abgleich vieler Ordner meldet in Schüben; verloren gehen darf
        // höchstens das Älteste, und das ist dann ohnehin überholt.
        const val PUFFER = 64
    }
}
