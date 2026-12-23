package de.rustymail.app.kern

import de.rustymail.core.Core
import de.rustymail.core.CoreConfig
import de.rustymail.core.CoreInterface
import de.rustymail.core.EventListener
import de.rustymail.core.Keyring
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.File

/** Woher die Bildschirme den Kern bekommen. In den Tests eine Attrappe ohne .so. */
fun interface KernQuelle {
    suspend fun kern(): CoreInterface
}

/**
 * Der eine Kern der App, beim ersten Bedarf geöffnet. `Kern.neu` öffnet die
 * Datenbank und ist deshalb ein blockierender Aufruf: auf [io], nicht auf dem
 * Hauptthread. Alle übrigen Aufrufe sind zwar `suspend`, laufen aber auf dem
 * Thread des Rufers — deshalb gibt es den Kern nur in [HintergrundKern] gehüllt.
 */
class RustKern(
    private val datenverzeichnis: File,
    private val tresor: Keyring,
    private val hoerer: EventListener,
    private val io: CoroutineDispatcher,
) : KernQuelle {
    private val sperre = Mutex()
    private var offen: CoreInterface? = null

    override suspend fun kern(): CoreInterface =
        sperre.withLock {
            offen ?: HintergrundKern(
                withContext(io) { Core(CoreConfig(datenverzeichnis.path), tresor, hoerer) },
                io,
            ).also { offen = it }
        }
}
