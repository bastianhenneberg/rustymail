package de.rustymail.app.kern

import de.rustymail.kern.Beobachtung
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * Hält die Konten frisch, solange die App vorn ist: je Konto eine
 * `Beobachtung` des Kerns (IMAP IDLE, sonst im Takt). Geht die App in den
 * Hintergrund, endet sie — Benachrichtigungen im Hintergrund sind ein
 * eigener Schritt (Push über einen Dienst, nicht eine offene Verbindung).
 */
class Wache(
    private val quelle: KernQuelle,
    private val bereich: CoroutineScope,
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
                laufende.values.forEach { it.anstossen() }
            }
        }
    }

    fun hintergrund() {
        bereich.launch {
            sperre.withLock {
                vorn = false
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
                laufende[kontoId]?.ordnerZeigen(ordnerId)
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
