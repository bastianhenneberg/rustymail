package de.rustymail.app.kern

import de.rustymail.kern.Beobachtung
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * Hält die Konten frisch, solange die App vorn ist: je Konto eine
 * `Beobachtung` des Kerns (IMAP IDLE, sonst im Takt). Geht die App in den
 * Hintergrund, endet sie — außer [wachBleiben] sagt ja (neue Post soll sich
 * melden und darf es): Dann läuft sie weiter, solange Android den Prozess
 * leben lässt, nur ohne gezeigten Ordner. Einen Dienst, der den Prozess
 * hält, oder Push gibt es nicht.
 */
class Wache(
    private val quelle: KernQuelle,
    private val bereich: CoroutineScope,
    private val wachBleiben: () -> Boolean = { false },
) {
    private val sperre = Mutex()
    private val laufende = mutableMapOf<String, Beobachtung>()
    private var vorn = false

    /** Der gezeigte Ordner je Konto: Er wird im kurzen Takt nachgefragt. */
    private val gezeigt = mutableMapOf<String, String?>()

    fun vordergrund() {
        bereich.launch {
            sperre.withLock {
                vorn = true
                starten()
                laufende.forEach { (kontoId, beobachtung) ->
                    beobachtung.ordnerZeigen(gezeigt[kontoId])
                    beobachtung.anstossen()
                }
            }
        }
    }

    fun hintergrund() {
        bereich.launch {
            sperre.withLock {
                vorn = false
                if (wachBleiben()) {
                    // Nur noch der Eingang zählt; kein Ordner wird im kurzen Takt gefragt.
                    laufende.values.forEach { it.ordnerZeigen(null) }
                    return@withLock
                }
                laufende.values.forEach { beobachtung ->
                    beobachtung.beenden()
                    beobachtung.close()
                }
                laufende.clear()
            }
        }
    }

    /**
     * Ein Konto kam dazu, ging oder zeigt auf einen anderen Server: die
     * Beobachtungen nachziehen. [neuStarten] beendet die eines bearbeiteten
     * Kontos, damit die neue mit den neuen Verbindungsdaten anfängt.
     */
    fun kontenGeaendert(neuStarten: String? = null) {
        bereich.launch {
            sperre.withLock {
                neuStarten?.let { kontoId ->
                    laufende.remove(kontoId)?.let {
                        it.beenden()
                        it.close()
                    }
                }
                if (vorn) starten()
            }
        }
    }

    fun ordnerZeigen(
        kontoId: String,
        ordnerId: String?,
    ) {
        bereich.launch {
            sperre.withLock {
                gezeigt[kontoId] = ordnerId
                if (vorn) laufende[kontoId]?.ordnerZeigen(ordnerId)
            }
        }
    }

    private suspend fun starten() {
        val kern = quelle.kern()
        val konten =
            try {
                kern.konten().map { it.id }.toSet()
            } catch (_: de.rustymail.kern.Fehler) {
                return
            }
        (laufende.keys - konten).forEach { weg ->
            laufende.remove(weg)?.let {
                it.beenden()
                it.close()
            }
        }
        (konten - laufende.keys).forEach { kontoId ->
            try {
                val beobachtung = kern.beobachten(kontoId)
                beobachtung.ordnerZeigen(gezeigt[kontoId])
                laufende[kontoId] = beobachtung
            } catch (_: de.rustymail.kern.Fehler) {
                // Das Konto meldet seinen Zustand selbst über die Ereignisse;
                // beim nächsten Vordergrund wird es wieder versucht.
            }
        }
    }
}
