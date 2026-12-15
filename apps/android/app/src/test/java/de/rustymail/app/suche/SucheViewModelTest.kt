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
import org.junit.Rule
import org.junit.Test

class SucheViewModelTest {
    @get:Rule val haupt = Hauptthread()

    private val gefragt = mutableListOf<String>()

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override suspend fun suchen(
                kontoId: String,
                abfrage: String,
                anzahl: UInt,
            ): Suchergebnis {
                gefragt += abfrage
                val stuecke = listOf(Textstueck(abfrage, true))
                val treffer = Suchtreffer("k1/INBOX", "INBOX", zeile(abfrage), stuecke, emptyList())
                return Suchergebnis(abfrage, listOf(treffer), nurLokal = true)
            }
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
