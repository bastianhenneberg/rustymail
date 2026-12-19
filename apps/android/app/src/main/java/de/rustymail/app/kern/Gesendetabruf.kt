package de.rustymail.app.kern

import de.rustymail.kern.Ereignis
import de.rustymail.kern.Fehler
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

    suspend fun hoeren(ereignisse: Flow<Ereignis>) =
        ereignisse.collect { ereignis ->
            if (ereignis is Ereignis.AbgleichFertig && ereignis.kontoId !in erledigt) {
                if (holen(ereignis.kontoId)) erledigt += ereignis.kontoId
            }
        }

    /**
     * Scheitert still, das kostet nur die eigenen Antworten. `false` auch,
     * solange der Kern den Ordner noch nicht kennt: Der nächste Abgleich
     * versucht es wieder.
     */
    suspend fun holen(kontoId: String): Boolean =
        try {
            quelle.kern().gesendetAbgleichen(kontoId)
        } catch (_: Fehler) {
            false
        }
}
