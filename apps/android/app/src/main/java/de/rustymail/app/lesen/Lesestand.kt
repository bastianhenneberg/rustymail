package de.rustymail.app.lesen

import de.rustymail.app.kern.Gesendetabruf
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.kern.Ereignis
import de.rustymail.kern.Fehler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Was vom Gespräch da ist und was davon offen steht, im [zustand] des Bildschirms. */
class Lesestand(
    private val zustand: MutableStateFlow<GespraechZustand>,
    private val quelle: KernQuelle,
    private val ort: Gespraechsort,
    private val falter: Falter,
    private val bilder: Mailbilder,
    private val bereich: CoroutineScope,
) {
    /** Laden und Nachziehen nacheinander: Eine ältere Antwort darf keine neuere überschreiben. */
    private val reihe = Mutex()

    internal suspend fun laden() =
        reihe.withLock {
            val kern = quelle.kern()
            val nachrichten = kern.gespraech(ort.ordnerId, ort.threadId)
            val fassungen = falter.falten(nachrichten)
            bilder.nachsehen(nachrichten.map { it.id })
            zustand.update {
                it.copy(
                    nachrichten = nachrichten,
                    stapel = Stapel.anfangs(nachrichten),
                    fassungen = fassungen,
                    laedt = false,
                )
            }
            if (nachrichten.any { it.ungelesen }) {
                kern.gelesenSetzen(ort.ordnerId, ort.threadId, true)
                gelesen(nachrichten.map { it.id }.toSet())
            }
        }

    internal suspend fun zuhoeren(ereignisse: Flow<Ereignis>) {
        val gesehen = mutableSetOf<String>()
        ereignisse.collect { ereignis ->
            // Der erste Abgleich eines Ordners zählt auch ohne Änderung: Nach einem
            // Druck auf eine Benachrichtigung kennt der Kern „Gesendet“ oft erst dann.
            if (ereignis is Ereignis.AbgleichFertig && ereignis.kontoId == ort.kontoId) {
                if (gesehen.add(ereignis.ordnerId) || ereignis.geaendert) nachziehen()
            }
        }
    }

    /** Still: Was dasteht, ist zu lesen, auch wenn das hier scheitert. */
    private suspend fun nachziehen() =
        reihe.withLock {
            if (zustand.value.nachrichten.isEmpty()) return@withLock
            try {
                val frisch = quelle.kern().gespraech(ort.ordnerId, ort.threadId)
                val nachrichten = nachgezogen(zustand.value.nachrichten, frisch)
                val fassungen = falter.falten(nachrichten)
                bilder.nachsehen(nachrichten.map { it.id })
                zustand.update { it.copy(nachrichten = nachrichten, fassungen = fassungen) }
            } catch (_: Fehler) {
                // Der nächste Abgleich versucht es wieder.
            }
        }

    /** Zurück aus der Schreibmaske: die eben gesendete Antwort aus „Gesendet“ holen; das Ereignis zieht nach. */
    fun eigeneHolen() {
        bereich.launch { Gesendetabruf(quelle).holen(ort.kontoId) }
    }

    /** Auf- und zuklappen. Eine ungelesene Nachricht, die dabei aufgeht, gilt als gelesen. */
    fun umklappen(schritt: (Stapel) -> Stapel) {
        zustand.update { it.copy(stapel = schritt(it.stapel)) }
        val stand = zustand.value
        val neue = stand.nachrichten.filter { it.ungelesen && it.id in stand.stapel.offen }.map { it.id }
        if (neue.isEmpty()) return
        bereich.launch {
            try {
                quelle.kern().nachrichtenGelesenSetzen(ort.ordnerId, ort.threadId, neue, true)
                gelesen(neue.toSet())
            } catch (fehler: Fehler) {
                zustand.update { it.copy(meldung = fehler.alsMeldung()) }
            }
        }
    }

    private fun gelesen(ids: Set<String>) =
        zustand.update { stand ->
            stand.copy(
                nachrichten = stand.nachrichten.map { if (it.id in ids) it.copy(ungelesen = false) else it },
            )
        }
}
