@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.einrichten

import de.rustymail.app.Hauptthread
import de.rustymail.app.kern.Browserlauf
import de.rustymail.app.kern.Lauscher
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.kern.Anbieter
import de.rustymail.kern.Angemeldet
import de.rustymail.kern.Browseranmeldung
import de.rustymail.kern.Fehler
import de.rustymail.kern.Gesundheit
import de.rustymail.kern.KernInterface
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** „Mit Google“ / „Mit Microsoft“ im ViewModel, mit Kern und Lauscher als Attrappe. */
class BrowseranmeldungTest {
    @get:Rule val haupt = Hauptthread()

    private val rueckkehr = CompletableDeferred<String>()
    private var geschlossen = 0
    private val lauscher =
        object : Lauscher {
            override fun umleitung(anbieter: Anbieter) = "http://localhost:4711"

            override suspend fun warten(anmeldung: Browseranmeldung): String = rueckkehr.await()

            override fun schliessen() {
                geschlossen++
            }
        }
    private val begonnen = mutableListOf<Pair<Anbieter, String>>()
    private val abgeschlossen = mutableListOf<String>()

    private fun kern(ablehnen: Fehler? = null): KernInterface =
        object : KernInterface by unbenutzterKern() {
            override suspend fun anmeldungBeginnen(
                anbieter: Anbieter,
                umleitung: String,
                kontoId: String?,
            ): Browseranmeldung {
                ablehnen?.let { throw it }
                begonnen += anbieter to umleitung
                return Browseranmeldung("https://anbieter.example/anmelden?state=z", "z")
            }

            override suspend fun anmeldungAbschliessen(rueckkehr: String): Angemeldet {
                abgeschlossen += rueckkehr
                return Angemeldet("k1", true, Gesundheit.Gut)
            }
        }

    private val vorn = CompletableDeferred<Unit>().apply { complete(Unit) }
    private var wach = 0
    private var freigegeben = 0

    private fun einrichten(
        kern: KernInterface,
        vorn: CompletableDeferred<Unit> = this.vorn,
    ) = EinrichtenViewModel(
        quelle(kern),
        Browserlauf(
            quelle(kern),
            lauscher = { lauscher },
            vorn = { vorn.await() },
            wachHalten = {
                wach++
                { freigegeben++ }
            },
        ),
    )

    @Test
    fun die_anmeldeseite_geht_auf_und_mit_der_rueckkehr_steht_das_konto() =
        runTest(haupt.dispatcher) {
            val einrichten = einrichten(kern())
            einrichten.mitAnbieter(Anbieter.MICROSOFT)
            testScheduler.advanceUntilIdle()

            val stand = einrichten.zustand.value
            assertEquals(Anbieter.MICROSOFT, stand.imBrowser)
            assertEquals("https://anbieter.example/anmelden?state=z", stand.browserOeffnen)
            assertEquals(listOf(Anbieter.MICROSOFT to "http://localhost:4711"), begonnen)
            einrichten.browserGeoeffnet()
            assertNull(einrichten.zustand.value.browserOeffnen)
            // Weggewischt: die Seite noch einmal.
            einrichten.browserNochEinmal()
            assertEquals("https://anbieter.example/anmelden?state=z", einrichten.zustand.value.browserOeffnen)

            rueckkehr.complete("http://127.0.0.1:4711/?code=c&state=z")
            testScheduler.advanceUntilIdle()

            assertEquals(listOf("http://127.0.0.1:4711/?code=c&state=z"), abgeschlossen)
            assertTrue(einrichten.zustand.value.fertig)
            assertNull(einrichten.zustand.value.imBrowser)
            assertEquals("der Port ist wieder frei", 1, geschlossen)
            assertEquals("wach gehalten, solange der Browser offen war", 1 to 1, wach to freigegeben)
        }

    @Test
    fun der_code_wird_erst_getauscht_wenn_die_app_vorn_ist() =
        runTest(haupt.dispatcher) {
            val hinten = CompletableDeferred<Unit>()
            val einrichten = einrichten(kern(), vorn = hinten)
            einrichten.mitAnbieter(Anbieter.MICROSOFT)
            testScheduler.runCurrent()
            rueckkehr.complete("http://127.0.0.1:4711/?code=c&state=z")
            testScheduler.runCurrent()
            // Im Hintergrund hätte die App kein Netz: noch kein Tausch.
            assertTrue(abgeschlossen.isEmpty())

            hinten.complete(Unit)
            testScheduler.runCurrent()
            assertEquals(1, abgeschlossen.size)
            assertTrue(einrichten.zustand.value.fertig)
        }

    @Test
    fun kommt_die_app_nicht_nach_vorn_wird_nach_der_frist_trotzdem_getauscht() =
        runTest(haupt.dispatcher) {
            val einrichten = einrichten(kern(), vorn = CompletableDeferred())
            einrichten.mitAnbieter(Anbieter.GOOGLE)
            testScheduler.runCurrent()
            rueckkehr.complete("http://127.0.0.1:4711/?code=c&state=z")
            testScheduler.advanceUntilIdle()
            assertEquals(1, abgeschlossen.size)
        }

    @Test
    fun abbrechen_beendet_das_warten_und_gibt_den_port_frei() =
        runTest(haupt.dispatcher) {
            val einrichten = einrichten(kern())
            einrichten.mitAnbieter(Anbieter.GOOGLE)
            testScheduler.advanceUntilIdle()
            einrichten.browserAbbrechen()
            testScheduler.advanceUntilIdle()

            assertNull(einrichten.zustand.value.imBrowser)
            assertFalse(einrichten.zustand.value.fertig)
            assertTrue(abgeschlossen.isEmpty())
            assertEquals(1, geschlossen)
            assertEquals(1 to 1, wach to freigegeben)
        }

    @Test
    fun fehlt_die_registrierung_sagt_der_kern_warum() =
        runTest(haupt.dispatcher) {
            val grund = "RustyMail ist bei Google noch nicht registriert."
            val einrichten = einrichten(kern(ablehnen = Fehler.Eingabe(grund)))
            einrichten.mitAnbieter(Anbieter.GOOGLE)
            testScheduler.advanceUntilIdle()

            assertEquals(grund, einrichten.zustand.value.anbieterMeldung)
            assertNull("nicht unten beim Passwort-Formular", einrichten.zustand.value.meldung)
            assertNull(einrichten.zustand.value.imBrowser)
            assertNull(einrichten.zustand.value.browserOeffnen)
            assertEquals(1, geschlossen)
        }

    @Test
    fun ein_zweiter_knopfdruck_beginnt_keine_zweite_anmeldung() =
        runTest(haupt.dispatcher) {
            val einrichten = einrichten(kern())
            einrichten.mitAnbieter(Anbieter.GOOGLE)
            testScheduler.advanceUntilIdle()
            einrichten.mitAnbieter(Anbieter.MICROSOFT)
            testScheduler.advanceUntilIdle()
            assertEquals(1, begonnen.size)
            assertEquals(Anbieter.GOOGLE, einrichten.zustand.value.imBrowser)
        }
}
