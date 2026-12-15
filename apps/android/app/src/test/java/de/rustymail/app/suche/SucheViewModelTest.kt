@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.suche

import de.rustymail.app.Hauptthread
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.app.zeile
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Suchergebnis
import de.rustymail.kern.Suchtreffer
import de.rustymail.kern.Textstueck
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class SucheViewModelTest {
    @get:Rule val haupt = Hauptthread()

    private val gefragt = mutableListOf<String>()
    private val beimServer = mutableListOf<String>()

    private fun treffer(
        ordner: String,
        id: String,
    ) = Suchtreffer("k1/$ordner", ordner, zeile(id), listOf(Textstueck(id, true)), emptyList())

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override suspend fun suchen(
                kontoId: String,
                abfrage: String,
                anzahl: UInt,
            ): Suchergebnis {
                gefragt += abfrage
                return Suchergebnis(
                    abfrage,
                    listOf(treffer("INBOX", abfrage)),
                    nurLokal = true,
                    nichtDurchsucht = emptyList(),
                )
            }

            override suspend fun suchenAufServer(
                kontoId: String,
                abfrage: String,
                anzahl: UInt,
            ): Suchergebnis {
                beimServer += abfrage
                return Suchergebnis(
                    abfrage,
                    listOf(treffer("INBOX", abfrage), treffer("Archiv", "alt")),
                    nurLokal = false,
                    nichtDurchsucht = listOf("k1/Kaputt"),
                )
            }
        }

    @Test
    fun beim_server_wird_nur_auf_wunsch_gesucht() =
        runTest(haupt.dispatcher) {
            val suche = SucheViewModel(quelle(kern), "k1")
            suche.eingeben("werk")
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<String>(), beimServer)
            assertTrue(suche.zustand.value.nurLokal)

            suche.aufDemServerSuchen()
            testScheduler.advanceUntilIdle()
            val zustand = suche.zustand.value
            assertEquals(listOf("werk"), beimServer)
            assertFalse(zustand.nurLokal)
            assertFalse(zustand.suchtAufDemServer)
            assertEquals(listOf("werk", "alt"), zustand.treffer.map { it.zeile.threadId })
            assertEquals(listOf("k1/Kaputt"), zustand.nichtDurchsucht)

            // Weitergetippt: wieder nur hier, und der Knopf ist wieder da.
            suche.eingeben("werkzeug")
            testScheduler.advanceUntilIdle()
            assertTrue(suche.zustand.value.nurLokal)
            assertEquals(
                listOf("werkzeug"),
                suche.zustand.value.treffer
                    .map { it.zeile.threadId },
            )
            assertEquals(emptyList<String>(), suche.zustand.value.nichtDurchsucht)
        }

    @Test
    fun die_antwort_des_servers_bleibt_auch_wenn_die_lokale_spaeter_kommt() =
        runTest(haupt.dispatcher) {
            val suche = SucheViewModel(quelle(kern), "k1")
            // Sofort Enter, bevor die Tipppause um ist.
            suche.eingeben("werk")
            suche.aufDemServerSuchen()
            testScheduler.advanceUntilIdle()
            assertFalse(suche.zustand.value.nurLokal)
            assertEquals(2, suche.zustand.value.treffer.size)
        }

    @Test
    fun ohne_eingabe_fragt_niemand_den_server() =
        runTest(haupt.dispatcher) {
            val suche = SucheViewModel(quelle(kern), "k1")
            suche.aufDemServerSuchen()
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<String>(), beimServer)
        }

    @Test
    fun beim_tippen_wird_nur_nach_der_pause_gesucht() =
        runTest(haupt.dispatcher) {
            val suche = SucheViewModel(quelle(kern), "k1")
            suche.eingeben("w")
            suche.eingeben("we")
            suche.eingeben("werk")
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("werk"), gefragt)
            assertEquals(
                listOf("werk"),
                suche.zustand.value.treffer
                    .map { it.zeile.threadId },
            )
        }

    @Test
    fun eine_geleerte_eingabe_leert_die_treffer() =
        runTest(haupt.dispatcher) {
            val suche = SucheViewModel(quelle(kern), "k1")
            suche.eingeben("werk")
            testScheduler.advanceUntilIdle()
            suche.eingeben("")
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<Suchtreffer>(), suche.zustand.value.treffer)
        }
}
