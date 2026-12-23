package de.rustymail.app.kern

import de.rustymail.core.CoreException
import de.rustymail.core.Event
import kotlinx.coroutines.flow.Flow

/**
 * Gleicht „Gesendet“ ab: Daraus kommen die eigenen Antworten eines
 * Gesprächs, und den Ordner öffnet kaum jemand. Einmal je Konto und Lauf der
 * App, und erst nach dem ersten Abgleich des Eingangs — beide teilen sich eine
 * Verbindung, und der Eingang soll nicht warten. Danach hält ihn der
 * Beobachter des Kerns frisch, aber erst nach Minuten.
 */
class Gesendetabruf(
    private val quelle: KernQuelle,
) {
    private val erledigt = mutableSetOf<String>()

    suspend fun hoeren(ereignisse: Flow<Event>) =
        ereignisse.collect { ereignis ->
            if (ereignis is Event.SyncFinished && ereignis.accountId !in erledigt) {
                if (holen(ereignis.accountId)) erledigt += ereignis.accountId
            }
        }

    /**
     * Scheitert still, das kostet nur die eigenen Antworten. `false` auch,
     * solange der Kern den Ordner noch nicht kennt: Der nächste Abgleich
     * versucht es wieder.
     */
    suspend fun holen(kontoId: String): Boolean =
        try {
            quelle.kern().syncSent(kontoId)
        } catch (_: CoreException) {
            false
        }
}
