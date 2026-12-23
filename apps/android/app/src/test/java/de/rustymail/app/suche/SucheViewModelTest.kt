@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.suche

import de.rustymail.app.Hauptthread
import de.rustymail.app.XmlTexts
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.app.zeile
import de.rustymail.core.CoreInterface
import de.rustymail.core.SearchHit
import de.rustymail.core.SearchResult
import de.rustymail.core.TextPiece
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
    ) = SearchHit("k1/$ordner", ordner, zeile(id), listOf(TextPiece(id, true)), emptyList())

    private val kern =
        object : CoreInterface by unbenutzterKern() {
            override suspend fun search(
                accountId: String,
                query: String,
                count: UInt,
            ): SearchResult {
                gefragt += query
                return SearchResult(
                    query,
                    listOf(treffer("INBOX", query)),
                    localOnly = true,
                    notSearchedFolders = emptyList(),
                )
            }

            override suspend fun searchOnServer(
                accountId: String,
                query: String,
                count: UInt,
            ): SearchResult {
                beimServer += query
                return SearchResult(
                    query,
                    listOf(treffer("INBOX", query), treffer("Archiv", "alt")),
                    localOnly = false,
                    notSearchedFolders = listOf("k1/Kaputt"),
                )
            }
        }

    @Test
    fun beim_server_wird_nur_auf_wunsch_gesucht() =
        runTest(haupt.dispatcher) {
            val suche = SucheViewModel(quelle(kern), "k1", texts = XmlTexts.GERMAN)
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
            assertEquals(listOf("werk", "alt"), zustand.treffer.map { it.row.threadId })
            assertEquals(listOf("k1/Kaputt"), zustand.nichtDurchsucht)

            // Weitergetippt: wieder nur hier, und der Knopf ist wieder da.
            suche.eingeben("werkzeug")
            testScheduler.advanceUntilIdle()
            assertTrue(suche.zustand.value.nurLokal)
            assertEquals(
                listOf("werkzeug"),
                suche.zustand.value.treffer
                    .map { it.row.threadId },
            )
            assertEquals(emptyList<String>(), suche.zustand.value.nichtDurchsucht)
        }

    @Test
    fun die_antwort_des_servers_bleibt_auch_wenn_die_lokale_spaeter_kommt() =
        runTest(haupt.dispatcher) {
            val suche = SucheViewModel(quelle(kern), "k1", texts = XmlTexts.GERMAN)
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
            val suche = SucheViewModel(quelle(kern), "k1", texts = XmlTexts.GERMAN)
            suche.aufDemServerSuchen()
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<String>(), beimServer)
        }

    @Test
    fun beim_tippen_wird_nur_nach_der_pause_gesucht() =
        runTest(haupt.dispatcher) {
            val suche = SucheViewModel(quelle(kern), "k1", texts = XmlTexts.GERMAN)
            suche.eingeben("w")
            suche.eingeben("we")
            suche.eingeben("werk")
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("werk"), gefragt)
            assertEquals(
                listOf("werk"),
                suche.zustand.value.treffer
                    .map { it.row.threadId },
            )
        }

    @Test
    fun eine_geleerte_eingabe_leert_die_treffer() =
        runTest(haupt.dispatcher) {
            val suche = SucheViewModel(quelle(kern), "k1", texts = XmlTexts.GERMAN)
            suche.eingeben("werk")
            testScheduler.advanceUntilIdle()
            suche.eingeben("")
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<SearchHit>(), suche.zustand.value.treffer)
        }
}
