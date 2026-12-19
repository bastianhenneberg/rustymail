@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.kern

import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.kern.Ereignis
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

class GesendetabrufTest {
    private val abgeglichen = mutableListOf<String>()
    private val antworten = ArrayDeque<() -> Boolean>()

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override suspend fun gesendetAbgleichen(kontoId: String): Boolean {
                abgeglichen += kontoId
                return antworten.removeFirstOrNull()?.invoke() ?: true
            }
        }

    private fun fertig(ordnerId: String) =
        Ereignis.AbgleichFertig(ordnerId.substringBefore('/'), ordnerId, 0u, geaendert = false)

    @Test
    fun gesendet_kommt_einmal_je_konto_nach_dem_ersten_abgleich() =
        runTest {
            val ereignisse =
                flowOf(
                    Ereignis.AbgleichLaeuft("k1", "k1/INBOX"),
                    fertig("k1/INBOX"),
                    fertig("k1/Sent"),
                    fertig("k2/INBOX"),
                )
            Gesendetabruf(quelle(kern)).hoeren(ereignisse)
            assertEquals(listOf("k1", "k2"), abgeglichen)
        }

    /** Erst ein Netzfehler, dann kennt der Kern den Ordner noch nicht, dann klappt es. */
    @Test
    fun ohne_erfolg_versucht_es_der_naechste_abgleich_wieder() =
        runTest {
            antworten += { throw Fehler.NichtGefunden("Netz") }
            antworten += { false }
            Gesendetabruf(quelle(kern)).hoeren(flowOf(*Array(5) { fertig("k1/INBOX") }))
            assertEquals(listOf("k1", "k1", "k1"), abgeglichen)
        }
}
