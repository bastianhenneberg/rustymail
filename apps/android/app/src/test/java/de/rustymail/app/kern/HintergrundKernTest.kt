package de.rustymail.app.kern

import de.rustymail.app.konto
import de.rustymail.app.unbenutzterKern
import de.rustymail.kern.Gesundheit
import de.rustymail.kern.KernInterface
import de.rustymail.kern.KontoAnsicht
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test
import java.util.concurrent.Executors

class HintergrundKernTest {
    private var ioThread: Thread? = null
    private val io = Executors.newSingleThreadExecutor { Thread(it).also { t -> ioThread = t } }
    private var gesehen: Thread? = null

    /** Merkt sich, auf welchem Thread der Kern gerufen wurde. */
    private val echt =
        object : KernInterface by unbenutzterKern() {
            override suspend fun konten(): List<KontoAnsicht> {
                gesehen = Thread.currentThread()
                return listOf(konto())
            }

            override suspend fun verbindungPruefen(kontoId: String): Gesundheit {
                gesehen = Thread.currentThread()
                return Gesundheit.Gut
            }
        }

    @After
    fun aufraeumen() = io.shutdown()

    @Test
    fun der_kern_laeuft_nie_auf_dem_thread_des_rufers() =
        runBlocking {
            val rufer = Thread.currentThread()
            val kern = HintergrundKern(echt, io.asCoroutineDispatcher())

            assertEquals(listOf(konto()), kern.konten())
            assertEquals(ioThread, gesehen)
            assertNotEquals(rufer, gesehen)

            gesehen = null
            assertEquals(Gesundheit.Gut, kern.verbindungPruefen("k1"))
            assertEquals(ioThread, gesehen)
        }

    @Test
    fun ohne_huelle_laeuft_er_auf_dem_rufer_das_ist_der_fehler() =
        runBlocking {
            // Gegenprobe: Der nackte Kern rechnet auf dem Thread, der ihn ruft —
            // auf Android also auf dem Hauptthread.
            echt.konten()
            assertEquals(Thread.currentThread(), gesehen)
        }
}
