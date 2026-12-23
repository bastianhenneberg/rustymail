@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.postfach

import de.rustymail.app.Hauptthread
import de.rustymail.app.kern.Ziel
import de.rustymail.app.konto
import de.rustymail.app.ordner
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.app.zeile
import de.rustymail.kern.Ereignis
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Listenfilter
import de.rustymail.kern.OrdnerAnsicht
import de.rustymail.kern.Ordnerrolle
import de.rustymail.kern.Sortierung
import de.rustymail.kern.ThreadSeite
import de.rustymail.kern.ThreadZeile
import de.rustymail.kern.Verschiebung
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class PostfachViewModelTest {
    @get:Rule val haupt = Hauptthread()

    private val ereignisse = MutableSharedFlow<Ereignis>(extraBufferCapacity = 8)
    private val gezeigt = mutableListOf<Pair<String, String?>>()
    private val abgeglichen = mutableListOf<String>()
    private val gelesen = mutableListOf<String>()
    private val gefragt = mutableListOf<Triple<Listenfilter, Sortierung?, String?>>()
    private val gemerkt = mutableMapOf<String, Sortierung>()
    private var weitereMarke: String? = null
    private var vorgeladen = 0u
    private var tresorKlemmt = false
    private var spaeter = emptyList<OrdnerAnsicht>()
    private var entwuerfe = emptyList<ThreadZeile>()
    private var beimServer = emptyList<ThreadZeile>()
    private var eingang = listOf(zeile("a", am = 2_000), zeile("b", am = 1_000))

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override suspend fun konten() = listOf(konto("k1"))

            override suspend fun ordner(kontoId: String): List<OrdnerAnsicht> {
                if (tresorKlemmt) throw Fehler.Speicher("Zugangsdaten nicht lesbar")
                return listOf(
                    ordner("Sent", Ordnerrolle.GESENDET),
                    ordner("Zeug", Ordnerrolle.SONSTIGER),
                    ordner("INBOX", Ordnerrolle.EINGANG, ungelesen = 1u),
                    ordner("Drafts", Ordnerrolle.ENTWUERFE),
                    ordner("Archive", Ordnerrolle.ARCHIV),
                ) + spaeter
            }

            override suspend fun gespraechsliste(
                ordnerId: String,
                filter: Listenfilter,
                marke: String?,
                anzahl: UInt,
                behalten: String?,
            ): ThreadSeite {
                gelesen += ordnerId
                gefragt += Triple(filter, gemerkt[ordnerId], marke)
                val zeilen = if (ordnerId == "k1/INBOX") eingang else emptyList()
                val passend = if (filter == Listenfilter.UNGELESEN) zeilen.filter { it.ungelesen } else zeilen
                return ThreadSeite(passend, weitereMarke.takeIf { marke == null })
            }

            override suspend fun sortierung(ordnerId: String) = gemerkt[ordnerId] ?: Sortierung.NEUESTE_ZUERST

            override suspend fun sortierungSetzen(
                ordnerId: String,
                sortierung: Sortierung,
            ) {
                gemerkt[ordnerId] = sortierung
            }

            override suspend fun abgleichen(ordnerId: String) {
                abgeglichen += ordnerId
                if (ordnerId == "k1/Drafts") entwuerfe = beimServer
            }

            override suspend fun entwuerfeAbgleichen(kontoId: String) {
                abgeglichen += "Entwürfe von $kontoId"
            }

            override suspend fun entwuerfe(ordnerId: String) = entwuerfe

            override suspend fun vorladen(
                ordnerId: String,
                anzahl: UInt,
            ) = vorgeladen

            override suspend fun ungelesenZaehlen(kontoId: String) = mapOf("k1/INBOX" to 3u)

            override suspend fun gespraecheVerschieben(
                ordnerId: String,
                threadIds: List<String>,
                nachOrdnerId: String,
            ): Verschiebung {
                umzuege += Triple(ordnerId, threadIds, nachOrdnerId)
                eingang = eingang.filter { it.threadId !in threadIds }
                return Verschiebung(ordnerId, nachOrdnerId, threadIds.size.toUInt(), listOf("<m@x>"), 0u, null, false)
            }

            override suspend fun gespraecheWegraeumen(
                ordnerId: String,
                threadIds: List<String>,
                ziel: Ordnerrolle,
            ): Verschiebung {
                // Wie der Kern: Ohne Message-ID gibt es keine Quittung zum Zurücknehmen.
                val nach = if (ziel == Ordnerrolle.ARCHIV) "k1/Archive" else "k1/Trash"
                return gespraecheVerschieben(ordnerId, threadIds, nach).copy(
                    messageIds = if (ziel == Ordnerrolle.ARCHIV) listOf("<m@x>") else emptyList(),
                )
            }

            override suspend fun verschiebenRueckgaengig(verschiebung: Verschiebung) {
                zurueck += verschiebung
            }

            override suspend fun gelesenSetzen(
                ordnerId: String,
                threadId: String,
                gelesen: Boolean,
            ) {
                marked += "$ordnerId $threadId seen=$gelesen"
            }

            override suspend fun markieren(
                ordnerId: String,
                threadId: String,
                markiert: Boolean,
            ) {
                marked += "$ordnerId $threadId flag=$markiert"
            }
        }

    private val marked = mutableListOf<String>()

    /** Seen and flagged change the rows at once and end the selection; the core gets each conversation. */
    @Test
    fun seen_and_flagged_go_to_the_core_and_show_at_once() =
        runTest(haupt.dispatcher) {
            eingang = listOf(zeile("a", ungelesen = true), zeile("b", ungelesen = true))
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            postfach.umzug.auswahlWechseln("a")
            postfach.flags.setSeen(listOf("a"), seen = true)
            val stand = postfach.zustand.value
            assertFalse(stand.zeilen.first { it.threadId == "a" }.ungelesen)
            assertTrue(stand.zeilen.first { it.threadId == "b" }.ungelesen)
            assertTrue(stand.auswahl.isEmpty())
            postfach.flags.setFlagged(listOf("a", "b"), flagged = true)
            testScheduler.advanceUntilIdle()
            assertEquals(
                listOf("k1/INBOX a seen=true", "k1/INBOX a flag=true", "k1/INBOX b flag=true"),
                marked,
            )
        }

    /** The spam folder is the core's choice, kept in the state for the bar. */
    @Test
    fun the_spam_folder_comes_from_the_core() =
        runTest(haupt.dispatcher) {
            val postfach =
                PostfachViewModel(
                    quelle(kern),
                    ereignisse,
                    zeigen = { _, _ -> },
                    anzeigename = { it.beschriftung },
                    spamFolder = { alle -> alle.firstOrNull { it.pfad == "Archive" } },
                )
            testScheduler.advanceUntilIdle()
            assertEquals(
                "k1/Archive",
                postfach.zustand.value.spamFolder
                    ?.id,
            )
        }

    private val umzuege = mutableListOf<Triple<String, List<String>, String>>()
    private val zurueck = mutableListOf<Verschiebung>()

    private fun postfach() =
        PostfachViewModel(
            quelle(kern),
            ereignisse,
            zeigen = { konto, ordner -> gezeigt += konto to ordner },
            anzeigename = { if (it.rolle == Ordnerrolle.EINGANG) "Posteingang" else it.beschriftung },
        )

    /** Das Absenderbild von Gesendetem zeigt den Empfänger, und der steht erst im geholten Text. */
    @Test
    fun nach_dem_vorladen_wird_die_liste_noch_einmal_gelesen() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()

            suspend fun lesungen(
                ordner: String,
                texte: UInt,
            ): Int {
                postfach.ordnerWaehlen("k1/Archive")
                testScheduler.advanceUntilIdle()
                gelesen.clear()
                vorgeladen = texte
                postfach.ordnerWaehlen(ordner)
                testScheduler.advanceUntilIdle()
                return gelesen.count { it == ordner }
            }
            // „Zeug“ steht für ein „Sent“ ohne Rolle.
            for (ordner in listOf("k1/Sent", "k1/Zeug", "k1/INBOX")) {
                assertEquals(ordner, 1, lesungen(ordner, 3u) - lesungen(ordner, 0u))
            }
        }

    /** Geschrieben auf einem anderen Gerät: da, sobald der Ordner offen ist (#1932). */
    @Test
    fun entwuerfe_von_anderen_geraeten_kommen_beim_oeffnen() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            beimServer = listOf(zeile("fern"))
            abgeglichen.clear()
            postfach.ordnerWaehlen("k1/Drafts")
            testScheduler.advanceUntilIdle()
            assertEquals(
                listOf("fern"),
                postfach.zustand.value.zeilen
                    .map { it.threadId },
            )
            // Erst die eigenen hin, sonst käme eine überholte Fassung zurück.
            assertEquals(listOf("Entwürfe von k1", "k1/Drafts"), abgeglichen)
        }

    @Test
    fun eine_benachrichtigung_holt_den_eingang_zurueck() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            postfach.ordnerWaehlen("k1/Archive")
            testScheduler.advanceUntilIdle()
            assertEquals("k1/Archive", postfach.zustand.value.ordnerId)

            postfach.eingangZeigen("k1", "k1/INBOX")
            testScheduler.advanceUntilIdle()
            val stand = postfach.zustand.value
            assertEquals("k1/INBOX", stand.ordnerId)
            assertEquals(listOf("a", "b"), stand.zeilen.map { it.threadId })
        }

    @Test
    fun beginnt_im_eingang_mit_den_systemordnern_vorn() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            val stand = postfach.zustand.value
            assertEquals(listOf("INBOX", "Drafts", "Sent", "Archive", "Zeug"), stand.ordner.map { it.pfad })
            // Die Namen kommen vom Kern (hier nachgeahmt), nicht vom Server.
            assertEquals("Posteingang", stand.ordner.first().beschriftung)
            assertEquals("k1/INBOX", stand.ordnerId)
            assertEquals(listOf("a", "b"), stand.zeilen.map { it.threadId })
            assertEquals(listOf("k1/INBOX"), abgeglichen)
            assertEquals(listOf("k1" to "k1/INBOX"), gezeigt)
            // Nach dem Abgleich zählt der eigene Bestand.
            assertEquals(3u, stand.ordner.first().ungelesen)
            assertFalse(stand.laedt)
            assertFalse(stand.gleichtAb)
        }

    @Test
    fun neue_post_aus_dem_abgleich_erscheint_ohne_zutun() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            eingang = listOf(zeile("neu", am = 3_000, ungelesen = true)) + eingang
            ereignisse.emit(Ereignis.AbgleichFertig("k1", "k1/INBOX", 1u, true))
            testScheduler.advanceUntilIdle()
            assertEquals(
                listOf("neu", "a", "b"),
                postfach.zustand.value.zeilen
                    .map { it.threadId },
            )
        }

    /** #1942: Ohne Kontowechsel, sobald der Hintergrund das Konto erreicht. */
    @Test
    fun ein_beim_start_gescheitertes_konto_laedt_sich_nach() =
        runTest(haupt.dispatcher) {
            tresorKlemmt = true
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<OrdnerAnsicht>(), postfach.zustand.value.ordner)

            tresorKlemmt = false
            ereignisse.emit(Ereignis.AbgleichFertig("k2", "k2/INBOX", 0u, false))
            testScheduler.advanceUntilIdle()
            assertNull(postfach.zustand.value.ordnerId)
            ereignisse.emit(Ereignis.AbgleichFertig("k1", "k1/INBOX", 0u, false))
            testScheduler.advanceUntilIdle()
            val stand = postfach.zustand.value
            assertEquals("k1/INBOX", stand.ordnerId)
            assertEquals(listOf("a", "b"), stand.zeilen.map { it.threadId })
        }

    @Test
    fun weggefallene_zeilen_verschwinden_und_geaenderte_werden_getauscht() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            ereignisse.emit(Ereignis.ZeilenWeg("k1/INBOX", listOf("b")))
            ereignisse.emit(Ereignis.ZeilenGeaendert("k1/INBOX", listOf(zeile("a", betreff = "Gelesen", am = 2_000))))
            testScheduler.advanceUntilIdle()
            assertEquals(
                listOf("Gelesen"),
                postfach.zustand.value.zeilen
                    .map { it.betreff },
            )
        }

    @Test
    fun eine_stoerung_im_hintergrund_wird_einmal_gemeldet() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            ereignisse.emit(Ereignis.Stoerung("Server schweigt"))
            testScheduler.advanceUntilIdle()
            assertEquals("Server schweigt", postfach.zustand.value.meldung)
            postfach.meldungGezeigt()
            assertEquals(null, postfach.zustand.value.meldung)
        }

    @Test
    fun archivieren_nimmt_die_zeile_sofort_und_bietet_rueckgaengig() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            postfach.umzug.wegraeumen(listOf("a"), Ziel.ARCHIV)
            testScheduler.advanceUntilIdle()
            val stand = postfach.zustand.value
            assertEquals(listOf("b"), stand.zeilen.map { it.threadId })
            assertEquals(listOf(Triple("k1/INBOX", listOf("a"), "k1/Archive")), umzuege)
            val quittung = requireNotNull(stand.quittung)
            assertEquals("1 Gespräch archiviert", quittung.text)
            postfach.umzug.rueckgaengig(quittung)
            testScheduler.advanceUntilIdle()
            assertEquals(listOf(quittung.verschiebung), zurueck)
            assertNull(postfach.zustand.value.quittung)
        }

    @Test
    fun ohne_message_id_gibt_es_kein_rueckgaengig_aber_einen_satz() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            postfach.umzug.wegraeumen(listOf("a", "b"), Ziel.PAPIERKORB)
            testScheduler.advanceUntilIdle()
            assertEquals(listOf(Triple("k1/INBOX", listOf("a", "b"), "k1/Trash")), umzuege)
            val quittung = requireNotNull(postfach.zustand.value.quittung)
            assertEquals("2 Gespräche gelöscht — nicht zurücknehmbar (ohne Message-ID)", quittung.text)
            assertNull(quittung.verschiebung)
        }

    @Test
    fun ein_filter_gilt_bis_zum_naechsten_ordner_und_auch_beim_blaettern() =
        runTest(haupt.dispatcher) {
            eingang = listOf(zeile("a", am = 2_000), zeile("b", am = 1_000, ungelesen = true))
            weitereMarke = "weiter"
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            postfach.liste.filtern(Listenfilter.UNGELESEN)
            testScheduler.advanceUntilIdle()
            assertEquals(
                listOf("b"),
                postfach.zustand.value.zeilen
                    .map { it.threadId },
            )
            postfach.mehr()
            testScheduler.advanceUntilIdle()
            assertEquals(Triple(Listenfilter.UNGELESEN, null, "weiter"), gefragt.last())
            // Auch neue Post liest die gefilterte Liste.
            ereignisse.emit(Ereignis.AbgleichFertig("k1", "k1/INBOX", 1u, true))
            testScheduler.advanceUntilIdle()
            assertEquals(Triple(Listenfilter.UNGELESEN, null, null), gefragt.last())

            postfach.ordnerWaehlen("k1/Archive")
            testScheduler.advanceUntilIdle()
            assertEquals(Listenfilter.ALLE, postfach.zustand.value.filter)
            assertEquals(Triple(Listenfilter.ALLE, null, null), gefragt.last())
        }

    @Test
    fun die_sortierung_gehoert_dem_ordner() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            postfach.liste.sortieren(Sortierung.AELTESTE_ZUERST)
            testScheduler.advanceUntilIdle()
            assertEquals(mapOf("k1/INBOX" to Sortierung.AELTESTE_ZUERST), gemerkt)
            // Gelesen wurde erst nach dem Merken.
            assertEquals(Sortierung.AELTESTE_ZUERST, gefragt.last().second)

            postfach.ordnerWaehlen("k1/Archive")
            testScheduler.advanceUntilIdle()
            assertEquals(Sortierung.NEUESTE_ZUERST, postfach.zustand.value.sortierung)
            postfach.ordnerWaehlen("k1/INBOX")
            testScheduler.advanceUntilIdle()
            assertEquals(Sortierung.AELTESTE_ZUERST, postfach.zustand.value.sortierung)
        }

    @Test
    fun auswahl_wechselt_und_geht_mit_dem_umzug() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            postfach.umzug.auswahlWechseln("a")
            postfach.umzug.auswahlWechseln("b")
            postfach.umzug.auswahlWechseln("b")
            assertEquals(setOf("a"), postfach.zustand.value.auswahl)
            postfach.umzug.verschieben(listOf("a"), "k1/Zeug")
            testScheduler.advanceUntilIdle()
            assertEquals(emptySet<String>(), postfach.zustand.value.auswahl)
            assertEquals(
                "1 Gespräch verschoben nach Zeug",
                postfach.zustand.value.quittung
                    ?.text,
            )
        }

    @Test
    fun herunterziehen_bringt_neue_ordner_mit() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            // Das erste Schlummern legt „Schlummern" beim Server an.
            spaeter = listOf(ordner("Schlummern", Ordnerrolle.SCHLUMMERN))
            postfach.aktualisieren()
            testScheduler.advanceUntilIdle()
            // Gleich hinter dem Eingang, wie auf dem Desktop.
            assertEquals(
                listOf("INBOX", "Schlummern"),
                postfach.zustand.value.ordner
                    .take(2)
                    .map { it.pfad },
            )
            assertEquals("k1/INBOX", postfach.zustand.value.ordnerId)
        }
}
