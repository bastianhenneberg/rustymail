@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.navigation

import de.rustymail.app.Hauptthread
import de.rustymail.app.XmlTexts
import de.rustymail.app.kern.Postziel
import de.rustymail.app.konto
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.core.ComposeKind
import de.rustymail.core.CoreInterface
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test

class AppViewModelTest {
    @get:Rule val haupt = Hauptthread()

    private val konten = CompletableDeferred<Unit>()

    private val kern =
        object : CoreInterface by unbenutzterKern() {
            override suspend fun accounts() = konten.await().let { listOf(konto("k1"), konto("k2")) }
        }

    private val eine = Postziel("k2", "k2/INBOX", "t1", "Angebot")
    private val mehrere = Postziel("k2", "k2/INBOX")

    @Test
    fun eine_nachricht_oeffnet_ihr_gespraech_ueber_dem_postfach() =
        runTest(haupt.dispatcher) {
            konten.complete(Unit)
            val app = AppViewModel(quelle(kern), texts = XmlTexts.GERMAN)
            testScheduler.advanceUntilIdle()
            app.oeffnen(Route.Schreiben(Schreibauftrag.Vorlage("k1", ComposeKind.NEW)))
            app.oeffnen(Route.Einstellungen)

            app.postOeffnen(eine)
            assertEquals(listOf(Route.Postfach, Route.Gespraech("k2/INBOX", "t1", "Angebot")), app.stapel.toList())
            assertEquals(eine, app.eingangWunsch)
            app.eingangGezeigt()
            assertNull(app.eingangWunsch)
        }

    @Test
    fun mehrere_nachrichten_zeigen_den_eingang() =
        runTest(haupt.dispatcher) {
            konten.complete(Unit)
            val app = AppViewModel(quelle(kern), texts = XmlTexts.GERMAN)
            testScheduler.advanceUntilIdle()
            app.oeffnen(Route.Suche("k1"))

            app.postOeffnen(mehrere)
            assertEquals(listOf<Route>(Route.Postfach), app.stapel.toList())
            assertEquals(mehrere, app.eingangWunsch)
        }

    @Test
    fun ein_ziel_vor_dem_ende_des_starts_wartet() =
        runTest(haupt.dispatcher) {
            val app = AppViewModel(quelle(kern), texts = XmlTexts.GERMAN)
            app.postOeffnen(eine)
            assertEquals(listOf<Route>(Route.Start), app.stapel.toList())
            assertNull(app.eingangWunsch)

            konten.complete(Unit)
            testScheduler.advanceUntilIdle()
            assertEquals(listOf(Route.Postfach, Route.Gespraech("k2/INBOX", "t1", "Angebot")), app.stapel.toList())
            assertEquals(eine, app.eingangWunsch)
        }
}
