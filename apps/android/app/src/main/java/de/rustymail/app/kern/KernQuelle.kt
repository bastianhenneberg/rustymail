package de.rustymail.app.kern

import de.rustymail.kern.Einrichtung
import de.rustymail.kern.EreignisHoerer
import de.rustymail.kern.Kern
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Tresor
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.File

/** Woher die Bildschirme den Kern bekommen. In den Tests eine Attrappe ohne .so. */
fun interface KernQuelle {
    suspend fun kern(): KernInterface
}

/**
 * Der eine Kern der App, beim ersten Bedarf geöffnet. `Kern.neu` öffnet die
 * Datenbank und ist deshalb ein blockierender Aufruf: auf [io], nicht auf dem
 * Hauptthread. Alle übrigen Aufrufe sind zwar `suspend`, laufen aber auf dem
 * Thread des Rufers — deshalb gibt es den Kern nur in [HintergrundKern] gehüllt.
 */
class RustKern(
    private val datenverzeichnis: File,
    private val tresor: Tresor,
    private val hoerer: EreignisHoerer,
    private val io: CoroutineDispatcher,
) : KernQuelle {
    private val sperre = Mutex()
    private var offen: KernInterface? = null

    override suspend fun kern(): KernInterface =
        sperre.withLock {
            offen ?: HintergrundKern(
                withContext(io) { Kern.neu(Einrichtung(datenverzeichnis.path), tresor, hoerer) },
                io,
            ).also { offen = it }
        }
}
