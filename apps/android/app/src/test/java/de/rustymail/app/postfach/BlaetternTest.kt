@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.postfach

import de.rustymail.app.Hauptthread
import de.rustymail.app.konto
import de.rustymail.app.ordner
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.app.zeile
import de.rustymail.kern.Ereignis
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Listenfilter
import de.rustymail.kern.Nachgeholt
import de.rustymail.kern.Ordnerrolle
import de.rustymail.kern.Sortierung
import de.rustymail.kern.ThreadSeite
import de.rustymail.kern.ThreadZeile
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** Bis zur ältesten Mail des Ordners (#11666). Die Marke ist hier die Stelle in der Liste. */
class BlaetternTest {
    @get:Rule val haupt = Hauptthread()

    private val ereignisse = MutableSharedFlow<Ereignis>(extraBufferCapacity = 8)
    private var hier = 200
    private val beimServer = 450
    private var jeNachschub = 200
    private var sortierung = Sortierung.NEUESTE_ZUERST
    private var fehler: Fehler? = null
    private var nachgeholt = 0

    /** Steht hinter der Stelle in der Marke. */
    private var markenart = "alt"

    /** Solange gesetzt, hängt die nächste Seite mit Marke. */
    private var seiteHaengt: CompletableDeferred<Unit>? = null

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override suspend fun konten() = listOf(konto("k1"))

            override suspend fun ordner(kontoId: String) =
                listOf(ordner("INBOX", Ordnerrolle.EINGANG), ordner("Sent", Ordnerrolle.GESENDET))

            override suspend fun gespraechsliste(
                ordnerId: String,
                filter: Listenfilter,
                marke: String?,
                anzahl: UInt,
                behalten: String?,
            ): ThreadSeite {
                val zeilen = if (filter == Listenfilter.ALLE) (1..hier).map(::mail) else emptyList()
                val ab = marke?.substringBefore(" ")?.toInt() ?: 0
                val bis = minOf(zeilen.size, ab + anzahl.toInt())
                val naechste = "$bis $markenart".takeIf { bis < zeilen.size }
                val seite = ThreadSeite(zeilen.subList(ab, bis), naechste, hier < beimServer)
                if (marke != null) seiteHaengt?.await()
                return seite
            }

            override suspend fun aeltereNachholen(ordnerId: String): Nachgeholt {
                nachgeholt++
                fehler?.let { throw it }
                val neue = minOf(jeNachschub, beimServer - hier)
                hier += neue
                return Nachgeholt(neue.toUInt(), hier < beimServer)
            }

            override suspend fun sortierung(ordnerId: String) = sortierung

            override suspend fun sortierungSetzen(
                ordnerId: String,
                sortierung: Sortierung,
            ) {
                this@BlaetternTest.sortierung = sortierung
            }

            override suspend fun abgleichen(ordnerId: String) = Unit

            override suspend fun vorladen(
                ordnerId: String,
                anzahl: UInt,
            ) = 0u

            override suspend fun ungelesenZaehlen(kontoId: String) = emptyMap<String, UInt>()
        }

    private fun mail(nummer: Int): ThreadZeile = zeile("t$nummer", am = 100_000L - nummer)

    private fun TestScope.postfach() =
        PostfachViewModel(quelle(kern), ereignisse, zeigen = { _, _ -> }, anzeigename = { it.pfad })
            .also { testScheduler.advanceUntilIdle() }

    private fun TestScope.mehr(postfach: PostfachViewModel) {
        postfach.mehr()
        testScheduler.advanceUntilIdle()
    }

    private val PostfachViewModel.stand get() = zustand.value

    @Test
    fun bis_zur_aeltesten_lueckenlos_und_ohne_doppelte() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            assertEquals(50, postfach.stand.zeilen.size)
            var schritte = 0
            while (postfach.stand.listenende != Listenende.ALLES) {
                mehr(postfach)
                assertTrue("hört nicht auf", ++schritte < 50)
            }
            assertEquals((1..450).map { "t$it" }, postfach.stand.zeilen.map { it.threadId })
            assertEquals(2, nachgeholt)
            mehr(postfach)
            assertEquals("am Ende wird nicht mehr gefragt", 2, nachgeholt)
        }

    @Test
    fun offline_wartet_bis_der_server_wieder_da_ist() =
        runTest(haupt.dispatcher) {
            hier = 10
            fehler = Fehler.NichtErreichbar("kein Netz")
            val postfach = postfach()
            mehr(postfach)
            assertEquals(Listenende.OFFLINE, postfach.stand.listenende)
            assertNull("ruhig, keine Leiste", postfach.stand.meldung)
            mehr(postfach)
            assertEquals("nicht von allein noch einmal", 1, nachgeholt)

            fehler = null
            ereignisse.emit(Ereignis.AbgleichFertig("k1", "k1/INBOX", 0u, false))
            testScheduler.advanceUntilIdle()
            assertEquals(Listenende.LAEDT, postfach.stand.listenende)
            mehr(postfach)
            assertEquals(100, postfach.stand.zeilen.size)
        }

    @Test
    fun ein_fehler_bleibt_stehen_bis_jemand_es_erneut_versucht() =
        runTest(haupt.dispatcher) {
            hier = 10
            fehler = Fehler.Unerwartet("NO")
            val postfach = postfach()
            mehr(postfach)
            assertEquals(Listenende.FEHLER, postfach.stand.listenende)
            mehr(postfach)
            assertEquals(1, nachgeholt)
            fehler = null
            postfach.blaettern.aeltereHolen()
            testScheduler.advanceUntilIdle()
            assertEquals(100, postfach.stand.zeilen.size)
        }

    /** Alles Nachgeholte gehörte zu Gesprächen, die schon dastehen. */
    @Test
    fun ohne_neue_zeile_geht_es_erst_auf_knopfdruck_weiter() =
        runTest(haupt.dispatcher) {
            hier = 10
            jeNachschub = 0
            val postfach = postfach()
            mehr(postfach)
            mehr(postfach)
            assertEquals(1, nachgeholt)
            assertEquals(Listenende.KNOPF, postfach.stand.listenende)
        }

    @Test
    fun gefiltert_oder_anders_sortiert_holt_nur_der_knopf() =
        runTest(haupt.dispatcher) {
            hier = 10
            val postfach = postfach()
            postfach.liste.filtern(Listenfilter.UNGELESEN)
            testScheduler.advanceUntilIdle()
            mehr(postfach)
            postfach.liste.filtern(Listenfilter.ALLE)
            postfach.liste.sortieren(Sortierung.AELTESTE_ZUERST)
            testScheduler.advanceUntilIdle()
            mehr(postfach)
            assertEquals(0, nachgeholt)
            assertTrue(postfach.stand.aeltereBeimServer)
            postfach.blaettern.aeltereHolen()
            testScheduler.advanceUntilIdle()
            assertEquals(100, postfach.stand.zeilen.size)
        }

    /** Noch steht die alte, kurze Liste da; ihr Ende sagt nichts über die neue. */
    @Test
    fun zwischen_wahl_und_neuer_liste_wird_nicht_geholt() =
        runTest(haupt.dispatcher) {
            hier = 10
            val postfach = postfach()
            postfach.liste.filtern(Listenfilter.UNGELESEN)
            testScheduler.advanceUntilIdle()
            postfach.liste.filtern(Listenfilter.ALLE)
            postfach.mehr()
            assertEquals(Nachschub.Wartet, postfach.stand.nachschub)
            testScheduler.advanceUntilIdle()
            assertEquals(0, nachgeholt)
        }

    @Test
    fun eine_haengende_seite_sperrt_die_naechste_liste_nicht() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            val haengt = CompletableDeferred<Unit>()
            seiteHaengt = haengt
            mehr(postfach)
            seiteHaengt = null
            postfach.ordnerWaehlen("k1/Sent")
            testScheduler.advanceUntilIdle()
            mehr(postfach)
            assertEquals(100, postfach.stand.zeilen.size)
            haengt.complete(Unit)
            testScheduler.advanceUntilIdle()
            assertEquals("die alte Seite gehört nicht hierher", 100, postfach.stand.zeilen.size)
        }

    /** Der Abgleich verschiebt die Marke; die Seite ab der alten wird verworfen. */
    @Test
    fun eine_seite_ab_alter_marke_sperrt_die_neue_nicht() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            val haengt = CompletableDeferred<Unit>()
            seiteHaengt = haengt
            mehr(postfach)
            markenart = "neu"
            ereignisse.emit(Ereignis.AbgleichFertig("k1", "k1/INBOX", 1u, true))
            testScheduler.advanceUntilIdle()
            seiteHaengt = null
            mehr(postfach)
            haengt.complete(Unit)
            testScheduler.advanceUntilIdle()
            assertEquals((1..100).map { "t$it" }, postfach.stand.zeilen.map { it.threadId })
        }

    @Test
    fun ein_abgleich_blaettert_nicht_zurueck() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            mehr(postfach)
            mehr(postfach)
            ereignisse.emit(Ereignis.AbgleichFertig("k1", "k1/INBOX", 1u, true))
            testScheduler.advanceUntilIdle()
            assertEquals(150, postfach.stand.zeilen.size)
        }
}
