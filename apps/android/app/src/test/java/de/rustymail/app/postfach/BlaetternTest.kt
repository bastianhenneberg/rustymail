@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.postfach

import de.rustymail.app.Hauptthread
import de.rustymail.app.XmlTexts
import de.rustymail.app.konto
import de.rustymail.app.ordner
import de.rustymail.app.quelle
import de.rustymail.app.ui.Texts
import de.rustymail.app.unbenutzterKern
import de.rustymail.app.zeile
import de.rustymail.core.BackfillResult
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import de.rustymail.core.Event
import de.rustymail.core.FolderInfo
import de.rustymail.core.FolderRole
import de.rustymail.core.ListFilter
import de.rustymail.core.SortOrder
import de.rustymail.core.ThreadPage
import de.rustymail.core.ThreadSummary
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

    private val ereignisse = MutableSharedFlow<Event>(extraBufferCapacity = 8)
    private var hier = 200
    private val beimServer = 450
    private var jeNachschub = 200
    private var sortierung = SortOrder.NEWEST_FIRST
    private var fehler: CoreException? = null
    private var nachgeholt = 0

    /** Steht hinter der Stelle in der Marke. */
    private var markenart = "alt"

    /** Solange gesetzt, hängt die nächste Seite mit Marke. */
    private var seiteHaengt: CompletableDeferred<Unit>? = null

    private val kern =
        object : CoreInterface by unbenutzterKern() {
            override suspend fun accounts() = listOf(konto("k1"))

            override suspend fun folders(accountId: String) =
                listOf(ordner("INBOX", FolderRole.INBOX), ordner("Sent", FolderRole.SENT))

            override suspend fun threadList(
                folderId: String,
                filter: ListFilter,
                marker: String?,
                count: UInt,
                keep: String?,
            ): ThreadPage {
                val zeilen = if (filter == ListFilter.ALL) (1..hier).map(::mail) else emptyList()
                val ab = marker?.substringBefore(" ")?.toInt() ?: 0
                val bis = minOf(zeilen.size, ab + count.toInt())
                val naechste = "$bis $markenart".takeIf { bis < zeilen.size }
                val seite = ThreadPage(zeilen.subList(ab, bis), naechste, hier < beimServer)
                if (marker != null) seiteHaengt?.await()
                return seite
            }

            override suspend fun backfillOlder(folderId: String): BackfillResult {
                nachgeholt++
                fehler?.let { throw it }
                val neue = minOf(jeNachschub, beimServer - hier)
                hier += neue
                return BackfillResult(neue.toUInt(), hier < beimServer)
            }

            override suspend fun sortOrder(folderId: String) = sortierung

            override suspend fun setSortOrder(
                folderId: String,
                sortOrder: SortOrder,
            ) {
                this@BlaetternTest.sortierung = sortOrder
            }

            override suspend fun sync(folderId: String) = Unit

            override suspend fun preload(
                folderId: String,
                count: UInt,
            ) = 0u

            override suspend fun countUnread(accountId: String) = emptyMap<String, UInt>()
        }

    private fun mail(nummer: Int): ThreadSummary = zeile("t$nummer", am = 100_000L - nummer)

    private fun TestScope.postfach() =
        PostfachViewModel(
            quelle(kern),
            ereignisse,
            zeigen = { _, _ -> },
            texts =
                object : Texts by XmlTexts.GERMAN {
                    override fun folderName(folder: FolderInfo) = folder.path
                },
        ).also { testScheduler.advanceUntilIdle() }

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
            fehler = CoreException.Unreachable("kein Netz")
            val postfach = postfach()
            mehr(postfach)
            assertEquals(Listenende.OFFLINE, postfach.stand.listenende)
            assertNull("ruhig, keine Leiste", postfach.stand.meldung)
            mehr(postfach)
            assertEquals("nicht von allein noch einmal", 1, nachgeholt)

            fehler = null
            ereignisse.emit(Event.SyncFinished("k1", "k1/INBOX", 0u, false))
            testScheduler.advanceUntilIdle()
            assertEquals(Listenende.LAEDT, postfach.stand.listenende)
            mehr(postfach)
            assertEquals(100, postfach.stand.zeilen.size)
        }

    @Test
    fun ein_fehler_bleibt_stehen_bis_jemand_es_erneut_versucht() =
        runTest(haupt.dispatcher) {
            hier = 10
            fehler = CoreException.Unexpected("NO")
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
            postfach.liste.filtern(ListFilter.UNREAD)
            testScheduler.advanceUntilIdle()
            mehr(postfach)
            postfach.liste.filtern(ListFilter.ALL)
            postfach.liste.sortieren(SortOrder.OLDEST_FIRST)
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
            postfach.liste.filtern(ListFilter.UNREAD)
            testScheduler.advanceUntilIdle()
            postfach.liste.filtern(ListFilter.ALL)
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
            ereignisse.emit(Event.SyncFinished("k1", "k1/INBOX", 1u, true))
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
            ereignisse.emit(Event.SyncFinished("k1", "k1/INBOX", 1u, true))
            testScheduler.advanceUntilIdle()
            assertEquals(150, postfach.stand.zeilen.size)
        }
}
