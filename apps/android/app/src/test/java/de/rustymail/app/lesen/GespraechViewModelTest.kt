@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.lesen

import de.rustymail.app.Hauptthread
import de.rustymail.app.nachricht
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.kern.Bilderfreigabe.KEINE
import de.rustymail.kern.Bilderfreigabe.SOFORT
import de.rustymail.kern.Bilderstand
import de.rustymail.kern.Ereignis
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Koerper
import de.rustymail.kern.NachrichtAnsicht
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test

class GespraechViewModelTest {
    @get:Rule val haupt = Hauptthread()

    private val ereignisse = MutableSharedFlow<Ereignis>(extraBufferCapacity = 8)
    private val abgeglichen = mutableListOf<String>()
    private val gelesen = mutableListOf<List<String>>()
    private var geholt = 0

    private fun mail(
        id: String,
        am: Long,
        ungelesen: Boolean = false,
    ) = nachricht(id, Koerper.Text("Text $id")).copy(ungelesen = ungelesen, gesendetAm = am)

    private var bestand = listOf(mail("1", 10), mail("3", 30, ungelesen = true))

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override suspend fun gespraech(
                ordnerId: String,
                threadId: String,
            ): List<NachrichtAnsicht> {
                geholt++
                return bestand
            }

            override suspend fun bilderstand(nachrichtIds: List<String>) =
                nachrichtIds.map { Bilderstand(it, "lena@localhost", if (it == "1") SOFORT else KEINE) }

            override suspend fun gelesenSetzen(
                ordnerId: String,
                threadId: String,
                gelesen: Boolean,
            ) = Unit

            override suspend fun nachrichtenGelesenSetzen(
                ordnerId: String,
                threadId: String,
                nachrichtIds: List<String>,
                gelesen: Boolean,
            ) {
                this@GespraechViewModelTest.gelesen += nachrichtIds
            }

            override suspend fun gesendetAbgleichen(kontoId: String): Boolean {
                abgeglichen += kontoId
                return true
            }
        }

    private fun gespraech() =
        GespraechViewModel(quelle(kern), Gespraechsort("k1/INBOX", "t1"), ereignisse, falter = { emptyMap() })

    private fun fertig(
        ordnerId: String,
        geaendert: Boolean,
        kontoId: String = "k1",
    ) = Ereignis.AbgleichFertig(kontoId, ordnerId, 0u, geaendert)

    @Test
    fun eine_eigene_antwort_aus_gesendet_kommt_dazu_ohne_etwas_zuzuklappen() =
        runTest(haupt.dispatcher) {
            val gespraech = gespraech()
            testScheduler.advanceUntilIdle()
            assertEquals(setOf("3"), gespraech.zustand.value.stapel.offen)
            assertFalse(
                gespraech.zustand.value.nachrichten
                    .any { it.ungelesen },
            )

            bestand = listOf(mail("1", 10), mail("2", 20), mail("3", 30), mail("4", 40))
            ereignisse.emit(fertig("k1/Sent", geaendert = true))
            testScheduler.advanceUntilIdle()
            val stand = gespraech.zustand.value
            assertEquals(listOf("1", "2", "3", "4"), stand.nachrichten.map { it.id })
            assertEquals(setOf("3"), stand.stapel.offen)
        }

    @Test
    fun bilder_freigegebener_absender_laden_ohne_antippen() =
        runTest(haupt.dispatcher) {
            val gespraech = gespraech()
            testScheduler.advanceUntilIdle()
            assertEquals(setOf("1"), gespraech.bilder.erlaubt.value)
        }

    /** Jeder Ordner einmal auch ohne Änderung, danach nur noch, wenn sich etwas tat. */
    @Test
    fun nur_was_das_gespraech_betreffen_kann_liest_neu() =
        runTest(haupt.dispatcher) {
            gespraech()
            testScheduler.advanceUntilIdle()
            assertEquals(1, geholt)
            ereignisse.emit(fertig("k2/Sent", geaendert = true, kontoId = "k2"))
            testScheduler.advanceUntilIdle()
            assertEquals(1, geholt)
            repeat(3) { ereignisse.emit(fertig("k1/Sent", geaendert = false)) }
            testScheduler.advanceUntilIdle()
            assertEquals(2, geholt)
            ereignisse.emit(fertig("k1/Sent", geaendert = true))
            testScheduler.advanceUntilIdle()
            assertEquals(3, geholt)
        }

    @Test
    fun neue_post_gilt_erst_als_gelesen_wenn_sie_aufgeklappt_wird() =
        runTest(haupt.dispatcher) {
            val gespraech = gespraech()
            testScheduler.advanceUntilIdle()
            bestand = bestand.map { it.copy(ungelesen = false) } + mail("5", 50, ungelesen = true)
            ereignisse.emit(fertig("k1/INBOX", geaendert = true))
            testScheduler.advanceUntilIdle()
            gespraech.lesestand.umklappen { it.nachrichtUmklappen("1") }
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<List<String>>(), gelesen)
            gespraech.lesestand.umklappen { it.nachrichtUmklappen("5") }
            testScheduler.advanceUntilIdle()
            assertEquals(listOf(listOf("5")), gelesen)
            assertFalse(
                gespraech.zustand.value.nachrichten
                    .any { it.ungelesen },
            )
        }

    @Test
    fun zurueck_aus_der_schreibmaske_wird_gesendet_geholt() =
        runTest(haupt.dispatcher) {
            val gespraech = gespraech()
            testScheduler.advanceUntilIdle()
            gespraech.lesestand.eigeneHolen()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("k1"), abgeglichen)
        }
}
