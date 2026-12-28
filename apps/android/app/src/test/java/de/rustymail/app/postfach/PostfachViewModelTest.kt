@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.postfach

import de.rustymail.app.Hauptthread
import de.rustymail.app.XmlTexts
import de.rustymail.app.kern.Ziel
import de.rustymail.app.konto
import de.rustymail.app.nachricht
import de.rustymail.app.ordner
import de.rustymail.app.quelle
import de.rustymail.app.ui.Texts
import de.rustymail.app.unbenutzterKern
import de.rustymail.app.zeile
import de.rustymail.core.Body
import de.rustymail.core.ComposeKind
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import de.rustymail.core.Draft
import de.rustymail.core.DraftContent
import de.rustymail.core.Event
import de.rustymail.core.FolderInfo
import de.rustymail.core.FolderRole
import de.rustymail.core.ListFilter
import de.rustymail.core.MoveReceipt
import de.rustymail.core.RefusedMoves
import de.rustymail.core.SortOrder
import de.rustymail.core.ThreadPage
import de.rustymail.core.ThreadSummary
import kotlinx.coroutines.CompletableDeferred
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

    private val retried = mutableListOf<RefusedMoves>()
    private val ereignisse = MutableSharedFlow<Event>(extraBufferCapacity = 8)
    private val gezeigt = mutableListOf<Pair<String, String?>>()
    private val abgeglichen = mutableListOf<String>()
    private val gelesen = mutableListOf<String>()
    private val gefragt = mutableListOf<Triple<ListFilter, SortOrder?, String?>>()
    private val gemerkt = mutableMapOf<String, SortOrder>()
    private var weitereMarke: String? = null
    private var vorgeladen = 0u
    private var tresorKlemmt = false
    private var spaeter = emptyList<FolderInfo>()
    private var entwuerfe = emptyList<ThreadSummary>()
    private var beimServer = emptyList<ThreadSummary>()
    private var eingang = listOf(zeile("a", am = 2_000), zeile("b", am = 1_000))

    /** The core asks the server for the folders before it moves anything. */
    private var moveMayRun = CompletableDeferred(Unit)

    private val kern =
        object : CoreInterface by unbenutzterKern() {
            override suspend fun accounts() = listOf(konto("k1"))

            override suspend fun folders(accountId: String): List<FolderInfo> {
                if (tresorKlemmt) throw CoreException.Store("Zugangsdaten nicht lesbar")
                return listOf(
                    ordner("Sent", FolderRole.SENT),
                    ordner("Zeug", FolderRole.OTHER),
                    ordner("INBOX", FolderRole.INBOX, ungelesen = 1u),
                    ordner("Drafts", FolderRole.DRAFTS),
                    ordner("Archive", FolderRole.ARCHIVE),
                ) + spaeter
            }

            override suspend fun threadList(
                folderId: String,
                filter: ListFilter,
                marker: String?,
                count: UInt,
                keep: String?,
            ): ThreadPage {
                gelesen += folderId
                gefragt += Triple(filter, gemerkt[folderId], marker)
                val zeilen = if (folderId == "k1/INBOX") eingang else emptyList()
                val passend = if (filter == ListFilter.UNREAD) zeilen.filter { it.unread } else zeilen
                return ThreadPage(passend, weitereMarke.takeIf { marker == null })
            }

            override suspend fun sortOrder(folderId: String) = gemerkt[folderId] ?: SortOrder.NEWEST_FIRST

            override suspend fun setSortOrder(
                folderId: String,
                sortOrder: SortOrder,
            ) {
                gemerkt[folderId] = sortOrder
            }

            override suspend fun sync(folderId: String) {
                abgeglichen += folderId
                if (folderId == "k1/Drafts") entwuerfe = beimServer
            }

            override suspend fun syncDrafts(accountId: String) {
                abgeglichen += "Entwürfe von $accountId"
            }

            override suspend fun drafts(folderId: String) = entwuerfe

            override suspend fun openDraft(
                folderId: String,
                key: String,
            ) = Draft(
                id = "draft-$key",
                state = 1,
                content = DraftContent("k1", ComposeKind.NEW, null, "", "", "", "", "", false, null),
                attachments = emptyList(),
                images = emptyList(),
                losesFormatting = false,
                sendingUnclearSince = null,
            )

            override suspend fun discardDraft(draftId: String) {
                entwuerfe = entwuerfe.filter { "draft-${it.threadId}" != draftId }
                abgeglichen += "discard $draftId"
            }

            override suspend fun preload(
                folderId: String,
                count: UInt,
            ) = vorgeladen

            override suspend fun countUnread(accountId: String) = mapOf("k1/INBOX" to 3u)

            override suspend fun moveThreads(
                folderId: String,
                threadIds: List<String>,
                toFolderId: String,
            ): MoveReceipt {
                moveMayRun.await()
                umzuege += Triple(folderId, threadIds, toFolderId)
                eingang = eingang.filter { it.threadId !in threadIds }
                return MoveReceipt(folderId, toFolderId, threadIds.size.toUInt(), listOf("<m@x>"), 0u, null, false)
            }

            override suspend fun putThreadsAway(
                folderId: String,
                threadIds: List<String>,
                target: FolderRole,
            ): MoveReceipt {
                // Wie der Kern: Ohne Message-ID gibt es keine Quittung zum Zurücknehmen.
                val nach = if (target == FolderRole.ARCHIVE) "k1/Archive" else "k1/Trash"
                return moveThreads(folderId, threadIds, nach).copy(
                    messageIds = if (target == FolderRole.ARCHIVE) listOf("<m@x>") else emptyList(),
                )
            }

            override suspend fun retryMove(refused: RefusedMoves) {
                retried += refused
            }

            override suspend fun undoMove(receipt: MoveReceipt) {
                zurueck += receipt
            }

            override suspend fun thread(
                folderId: String,
                threadId: String,
            ) = listOf("first", "last").map { nachricht("$folderId/$threadId/$it", Body.Text("")) }

            override suspend fun setSeen(
                folderId: String,
                threadId: String,
                read: Boolean,
            ) {
                marked += "$folderId $threadId seen=$read"
            }

            override suspend fun setFlagged(
                folderId: String,
                threadId: String,
                flagged: Boolean,
            ) {
                marked += "$folderId $threadId flag=$flagged"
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
            assertFalse(stand.zeilen.first { it.threadId == "a" }.unread)
            assertTrue(stand.zeilen.first { it.threadId == "b" }.unread)
            assertTrue(stand.auswahl.isEmpty())
            postfach.flags.setFlagged(listOf("a", "b"), flagged = true)
            testScheduler.advanceUntilIdle()
            assertEquals(
                listOf("k1/INBOX a seen=true", "k1/INBOX a flag=true", "k1/INBOX b flag=true"),
                marked,
            )
        }

    /** An answer from the list goes to the last message, as on iOS (#12058). */
    @Test
    fun an_answer_from_the_list_refers_to_the_last_message() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            val found = mutableListOf<Pair<String, String>>()
            postfach.reply.target("a") { account, message -> found += account to message }
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("k1" to "k1/INBOX/a/last"), found)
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
                    folderForRole = { all, role ->
                        all.firstOrNull { role == FolderRole.SPAM && it.path == "Archive" }
                    },
                    texts = XmlTexts.GERMAN,
                )
            testScheduler.advanceUntilIdle()
            assertEquals(
                "k1/Archive",
                postfach.zustand.value.spamFolder
                    ?.id,
            )
        }

    private val umzuege = mutableListOf<Triple<String, List<String>, String>>()
    private val zurueck = mutableListOf<MoveReceipt>()

    private fun postfach(texts: Texts = XmlTexts.GERMAN) =
        PostfachViewModel(
            quelle(kern),
            ereignisse,
            zeigen = { konto, ordner -> gezeigt += konto to ordner },
            texts =
                object : Texts by texts {
                    override fun folderName(folder: FolderInfo) =
                        if (folder.role == FolderRole.INBOX) "Posteingang" else folder.label
                },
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
            assertEquals(listOf("INBOX", "Drafts", "Sent", "Archive", "Zeug"), stand.ordner.map { it.path })
            // Die Namen kommen vom Kern (hier nachgeahmt), nicht vom Server.
            assertEquals("Posteingang", stand.ordner.first().label)
            assertEquals("k1/INBOX", stand.ordnerId)
            assertEquals(listOf("a", "b"), stand.zeilen.map { it.threadId })
            assertEquals(listOf("k1/INBOX"), abgeglichen)
            assertEquals(listOf("k1" to "k1/INBOX"), gezeigt)
            // Nach dem Abgleich zählt der eigene Bestand.
            assertEquals(3u, stand.ordner.first().unread)
            assertFalse(stand.laedt)
            assertFalse(stand.gleichtAb)
        }

    @Test
    fun neue_post_aus_dem_abgleich_erscheint_ohne_zutun() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            eingang = listOf(zeile("neu", am = 3_000, ungelesen = true)) + eingang
            ereignisse.emit(Event.SyncFinished("k1", "k1/INBOX", 1u, true))
            testScheduler.advanceUntilIdle()
            assertEquals(
                listOf("neu", "a", "b"),
                postfach.zustand.value.zeilen
                    .map { it.threadId },
            )
        }

    /** #12026: archiving creates "Archive / 2024"; the list has it without a sync. */
    @Test
    fun a_new_folder_appears_by_itself() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            val before = postfach.zustand.value
            spaeter = listOf(ordner("Archive/2024", FolderRole.OTHER))
            ereignisse.emit(Event.FoldersChanged("k2"))
            testScheduler.advanceUntilIdle()
            assertEquals(
                before.ordner.map { it.path },
                postfach.zustand.value.ordner
                    .map { it.path },
            )
            ereignisse.emit(Event.FoldersChanged("k1"))
            testScheduler.advanceUntilIdle()
            val stand = postfach.zustand.value
            assertTrue(stand.ordner.any { it.path == "Archive/2024" })
            assertEquals(before.ordnerId, stand.ordnerId)
            assertEquals(before.zeilen, stand.zeilen)
        }

    /** #1942: Ohne Kontowechsel, sobald der Hintergrund das Konto erreicht. */
    @Test
    fun ein_beim_start_gescheitertes_konto_laedt_sich_nach() =
        runTest(haupt.dispatcher) {
            tresorKlemmt = true
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<FolderInfo>(), postfach.zustand.value.ordner)

            tresorKlemmt = false
            ereignisse.emit(Event.SyncFinished("k2", "k2/INBOX", 0u, false))
            testScheduler.advanceUntilIdle()
            assertNull(postfach.zustand.value.ordnerId)
            ereignisse.emit(Event.SyncFinished("k1", "k1/INBOX", 0u, false))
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
            ereignisse.emit(Event.RowsGone("k1/INBOX", listOf("b")))
            ereignisse.emit(Event.RowsChanged("k1/INBOX", listOf(zeile("a", betreff = "Gelesen", am = 2_000))))
            testScheduler.advanceUntilIdle()
            assertEquals(
                listOf("Gelesen"),
                postfach.zustand.value.zeilen
                    .map { it.subject },
            )
        }

    @Test
    fun eine_stoerung_im_hintergrund_wird_einmal_gemeldet() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            ereignisse.emit(Event.Failure("Server schweigt"))
            testScheduler.advanceUntilIdle()
            assertEquals("Server schweigt", postfach.zustand.value.meldung)
            postfach.meldungGezeigt()
            assertEquals(null, postfach.zustand.value.meldung)
        }

    /** Bug #2005: refused by the server, so the person hears of it and can try again. */
    @Test
    fun a_refused_delete_is_shown_and_can_be_tried_again() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            val refused = RefusedMoves("k1/INBOX", "k1/Trash", listOf("k1/INBOX/1"), 1u)
            ereignisse.emit(Event.MoveRefused("1 Nachricht konnte nicht gelöscht werden", refused))
            testScheduler.advanceUntilIdle()
            val notice = requireNotNull(postfach.zustand.value.refused)
            assertEquals("1 Nachricht konnte nicht gelöscht werden", notice.text)
            postfach.refusals.retry(notice.refused)
            testScheduler.advanceUntilIdle()
            assertEquals(listOf(refused), retried)
            assertNull(postfach.zustand.value.refused)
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

    private fun rowsOf(mailbox: PostfachViewModel): List<String> {
        val rows = mailbox.zustand.value.zeilen
        return rows.map { it.threadId }
    }

    /** The rows came back for a moment and left again: the list jumped twice (#11980). */
    @Test
    fun a_sync_while_rows_are_leaving_does_not_bring_them_back() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            moveMayRun = CompletableDeferred()
            postfach.umzug.wegraeumen(listOf("a"), Ziel.PAPIERKORB)
            testScheduler.advanceUntilIdle()
            ereignisse.emit(Event.SyncFinished("k1", "k1/INBOX", 0u, true))
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("b"), rowsOf(postfach))
            ereignisse.emit(Event.RowsChanged("k1/INBOX", eingang))
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("b"), rowsOf(postfach))
            moveMayRun.complete(Unit)
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("b"), rowsOf(postfach))
        }

    /** The copy on the server goes at once, as on iOS, not only with the next sync (#12070). */
    @Test
    fun a_discarded_draft_leaves_the_server_too() =
        runTest(haupt.dispatcher) {
            beimServer = listOf(zeile("x"), zeile("y"))
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            postfach.ordnerWaehlen("k1/Drafts")
            testScheduler.advanceUntilIdle()
            abgeglichen.clear()
            postfach.umzug.entwuerfeVerwerfen(listOf("x"))
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("y"), rowsOf(postfach))
            assertEquals(listOf("discard draft-x", "Entwürfe von k1"), abgeglichen)
        }

    /** What the core could not move is in the list again. */
    @Test
    fun rows_that_could_not_leave_come_back() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            moveMayRun = CompletableDeferred()
            postfach.umzug.wegraeumen(listOf("a"), Ziel.PAPIERKORB)
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("b"), rowsOf(postfach))
            moveMayRun.completeExceptionally(CoreException.NotFound("Papierkorb"))
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("a", "b"), rowsOf(postfach))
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
    fun receipts_in_english() =
        runTest(haupt.dispatcher) {
            val postfach = postfach(XmlTexts.ENGLISH)
            testScheduler.advanceUntilIdle()
            postfach.umzug.wegraeumen(listOf("a"), Ziel.ARCHIV)
            testScheduler.advanceUntilIdle()
            assertEquals("1 conversation archived", requireNotNull(postfach.zustand.value.quittung).text)
        }

    @Test
    fun ein_filter_gilt_bis_zum_naechsten_ordner_und_auch_beim_blaettern() =
        runTest(haupt.dispatcher) {
            eingang = listOf(zeile("a", am = 2_000), zeile("b", am = 1_000, ungelesen = true))
            weitereMarke = "weiter"
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            postfach.liste.filtern(ListFilter.UNREAD)
            testScheduler.advanceUntilIdle()
            assertEquals(
                listOf("b"),
                postfach.zustand.value.zeilen
                    .map { it.threadId },
            )
            postfach.mehr()
            testScheduler.advanceUntilIdle()
            assertEquals(Triple(ListFilter.UNREAD, null, "weiter"), gefragt.last())
            // Auch neue Post liest die gefilterte Liste.
            ereignisse.emit(Event.SyncFinished("k1", "k1/INBOX", 1u, true))
            testScheduler.advanceUntilIdle()
            assertEquals(Triple(ListFilter.UNREAD, null, null), gefragt.last())

            postfach.ordnerWaehlen("k1/Archive")
            testScheduler.advanceUntilIdle()
            assertEquals(ListFilter.ALL, postfach.zustand.value.filter)
            assertEquals(Triple(ListFilter.ALL, null, null), gefragt.last())
        }

    @Test
    fun die_sortierung_gehoert_dem_ordner() =
        runTest(haupt.dispatcher) {
            val postfach = postfach()
            testScheduler.advanceUntilIdle()
            postfach.liste.sortieren(SortOrder.OLDEST_FIRST)
            testScheduler.advanceUntilIdle()
            assertEquals(mapOf("k1/INBOX" to SortOrder.OLDEST_FIRST), gemerkt)
            // Gelesen wurde erst nach dem Merken.
            assertEquals(SortOrder.OLDEST_FIRST, gefragt.last().second)

            postfach.ordnerWaehlen("k1/Archive")
            testScheduler.advanceUntilIdle()
            assertEquals(SortOrder.NEWEST_FIRST, postfach.zustand.value.sortierung)
            postfach.ordnerWaehlen("k1/INBOX")
            testScheduler.advanceUntilIdle()
            assertEquals(SortOrder.OLDEST_FIRST, postfach.zustand.value.sortierung)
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
            spaeter = listOf(ordner("Schlummern", FolderRole.SNOOZED))
            postfach.aktualisieren()
            testScheduler.advanceUntilIdle()
            // Gleich hinter dem Eingang, wie auf dem Desktop.
            assertEquals(
                listOf("INBOX", "Schlummern"),
                postfach.zustand.value.ordner
                    .take(2)
                    .map { it.path },
            )
            assertEquals("k1/INBOX", postfach.zustand.value.ordnerId)
        }
}
