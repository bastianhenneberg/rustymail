@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.postfach

import de.rustymail.app.Hauptthread
import de.rustymail.app.XmlTexts
import de.rustymail.app.kern.Anzeige
import de.rustymail.app.kern.AreaFilter
import de.rustymail.app.kern.AreaFilterChoice
import de.rustymail.app.kern.Benachrichtigungen
import de.rustymail.app.kern.Gemeldet
import de.rustymail.app.kern.Postmelder
import de.rustymail.app.konto
import de.rustymail.app.ordner
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.app.zeile
import de.rustymail.core.AccountArea
import de.rustymail.core.CoreInterface
import de.rustymail.core.Event
import de.rustymail.core.FolderInfo
import de.rustymail.core.FolderRole
import de.rustymail.core.ListFilter
import de.rustymail.core.NewMessage
import de.rustymail.core.SortOrder
import de.rustymail.core.ThreadPage
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** "Alle · Privat · Geschäftlich" in the mailbox (#12120). */
class AreaSwitchTest {
    @get:Rule val main = Hauptthread()

    @get:Rule val folder = TemporaryFolder()

    private var accounts = listOf(private("home"), business("work"), private("club"))
    private val remembered = mutableListOf<AreaFilter>()

    /** Accounts whose folders the core hands out only when the test says so. */
    private val held = mutableMapOf<String, CompletableDeferred<Unit>>()

    private val core =
        object : CoreInterface by unbenutzterKern() {
            override suspend fun accounts() = accounts

            override suspend fun folders(accountId: String): List<FolderInfo> {
                held[accountId]?.await()
                return listOf(ordner("INBOX", FolderRole.INBOX, konto = accountId))
            }

            override suspend fun threadList(
                folderId: String,
                filter: ListFilter,
                marker: String?,
                count: UInt,
                keep: String?,
            ) = ThreadPage(listOf(zeile("mail in $folderId")), null)

            override suspend fun sortOrder(folderId: String) = SortOrder.NEWEST_FIRST

            override suspend fun sync(folderId: String) = Unit

            override suspend fun preload(
                folderId: String,
                count: UInt,
            ) = 0u

            override suspend fun countUnread(accountId: String) = emptyMap<String, UInt>()
        }

    private fun private(id: String) = konto(id)

    private fun business(id: String) = konto(id).copy(area = AccountArea.BUSINESS)

    private fun TestScope.mailbox(area: AreaFilter = AreaFilter.ALL): PostfachViewModel {
        val mailbox =
            PostfachViewModel(
                quelle(core),
                emptyFlow(),
                zeigen = { _, _ -> },
                texts = XmlTexts.GERMAN,
                areaAtStart = area,
                rememberArea = { remembered += it },
            )
        testScheduler.advanceUntilIdle()
        return mailbox
    }

    private fun TestScope.choose(
        mailbox: PostfachViewModel,
        filter: AreaFilter,
    ) {
        mailbox.area.choose(filter)
        testScheduler.advanceUntilIdle()
    }

    private fun PostfachViewModel.listed(): List<String> {
        val state = zustand.value
        return state.shownAccounts.map { it.id }
    }

    private fun PostfachViewModel.assertOpen(accountId: String) {
        val state = zustand.value
        assertEquals(accountId, state.kontoId)
        assertEquals("$accountId/INBOX", state.ordnerId)
        assertEquals(listOf("mail in $accountId/INBOX"), state.zeilen.map { it.threadId })
    }

    @Test
    fun only_the_accounts_of_the_area_are_listed() =
        runTest(main.dispatcher) {
            val mailbox = mailbox()
            assertEquals(listOf("home", "work", "club"), mailbox.listed())
            choose(mailbox, AreaFilter.BUSINESS)
            assertEquals(listOf("work"), mailbox.listed())
            choose(mailbox, AreaFilter.PRIVATE)
            assertEquals(listOf("home", "club"), mailbox.listed())
            assertEquals(listOf(AreaFilter.BUSINESS, AreaFilter.PRIVATE), remembered)
        }

    @Test
    fun a_hidden_account_gives_way_to_the_first_one_shown() =
        runTest(main.dispatcher) {
            val mailbox = mailbox()
            mailbox.assertOpen("home")
            choose(mailbox, AreaFilter.BUSINESS)
            mailbox.assertOpen("work")
        }

    @Test
    fun an_account_of_the_area_stays_open() =
        runTest(main.dispatcher) {
            val mailbox = mailbox()
            mailbox.kontoWaehlen("club")
            testScheduler.advanceUntilIdle()
            choose(mailbox, AreaFilter.PRIVATE)
            mailbox.assertOpen("club")
            choose(mailbox, AreaFilter.ALL)
            mailbox.assertOpen("club")
        }

    @Test
    fun the_area_chosen_last_applies_from_the_start() =
        runTest(main.dispatcher) {
            val mailbox = mailbox(AreaFilter.BUSINESS)
            assertEquals(AreaFilter.BUSINESS, mailbox.zustand.value.area)
            mailbox.assertOpen("work")
        }

    @Test
    fun without_an_account_in_the_area_the_list_is_empty_and_all_brings_it_back() =
        runTest(main.dispatcher) {
            accounts = listOf(private("home"))
            val mailbox = mailbox()
            mailbox.liste.filtern(ListFilter.UNREAD)
            testScheduler.advanceUntilIdle()
            choose(mailbox, AreaFilter.BUSINESS)
            val state = mailbox.zustand.value
            assertTrue(state.noAccountInArea)
            assertNull(state.kontoId)
            assertNull(state.ordnerId)
            assertTrue(state.ordner.isEmpty() && state.zeilen.isEmpty())
            assertFalse(state.laedt)
            // No chip of a filter above a list that is not there.
            assertTrue(state.listeInVorgabe)
            // Coming back from the settings changes nothing about it.
            mailbox.neuLesen()
            testScheduler.advanceUntilIdle()
            assertTrue(mailbox.zustand.value.noAccountInArea)
            choose(mailbox, AreaFilter.ALL)
            assertFalse(mailbox.zustand.value.noAccountInArea)
            mailbox.assertOpen("home")
        }

    /** The folders of the first choice arrive after the second one. */
    @Test
    fun a_late_answer_does_not_bring_the_hidden_account_back() =
        runTest(main.dispatcher) {
            val mailbox = mailbox()
            held["work"] = CompletableDeferred()
            choose(mailbox, AreaFilter.BUSINESS)
            choose(mailbox, AreaFilter.PRIVATE)
            mailbox.assertOpen("home")
            held.getValue("work").complete(Unit)
            testScheduler.advanceUntilIdle()
            mailbox.assertOpen("home")
            assertEquals(
                listOf("home/INBOX"),
                mailbox.zustand.value.ordner
                    .map { it.id },
            )
        }

    @Test
    fun an_account_moved_to_the_other_area_gives_way() =
        runTest(main.dispatcher) {
            val mailbox = mailbox(AreaFilter.PRIVATE)
            mailbox.assertOpen("home")
            accounts = listOf(business("home"), business("work"), private("club"))
            mailbox.neuLesen()
            testScheduler.advanceUntilIdle()
            mailbox.assertOpen("club")
        }

    /** As before the switch: the press leads to the mail, and the area stays as it is. */
    @Test
    fun a_notification_opens_the_inbox_of_a_hidden_account() =
        runTest(main.dispatcher) {
            val mailbox = mailbox(AreaFilter.PRIVATE)
            mailbox.eingangZeigen("work", "work/INBOX")
            mailbox.neuLesen()
            testScheduler.advanceUntilIdle()
            mailbox.assertOpen("work")
            assertEquals(AreaFilter.PRIVATE, mailbox.zustand.value.area)
            assertTrue(remembered.isEmpty())
            // Until one chooses something else.
            choose(mailbox, AreaFilter.ALL)
            choose(mailbox, AreaFilter.PRIVATE)
            mailbox.assertOpen("home")
        }

    /** Listed while it is open, in its usual place, and gone with the next choice. */
    @Test
    fun a_hidden_account_is_listed_as_long_as_it_is_open() =
        runTest(main.dispatcher) {
            val mailbox = mailbox(AreaFilter.PRIVATE)
            assertEquals(listOf("home", "club"), mailbox.listed())
            mailbox.eingangZeigen("work", "work/INBOX")
            mailbox.neuLesen()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("home", "work", "club"), mailbox.listed())
            mailbox.kontoWaehlen("club")
            testScheduler.advanceUntilIdle()
            mailbox.assertOpen("club")
            assertEquals(listOf("home", "club"), mailbox.listed())
        }

    /** The press starts the app: the accounts are not known yet when it arrives. */
    @Test
    fun a_notification_opens_the_hidden_inbox_from_a_cold_start() =
        runTest(main.dispatcher) {
            val mailbox =
                PostfachViewModel(
                    quelle(core),
                    emptyFlow(),
                    zeigen = { _, _ -> },
                    texts = XmlTexts.GERMAN,
                    areaAtStart = AreaFilter.PRIVATE,
                )
            mailbox.eingangZeigen("work", "work/INBOX")
            mailbox.neuLesen()
            testScheduler.advanceUntilIdle()
            mailbox.assertOpen("work")
        }

    /** Hidden is hidden in the list only: new mail notifies from every account. */
    @Test
    fun new_mail_of_a_hidden_account_notifies() =
        runTest(main.dispatcher) {
            val events = MutableSharedFlow<Event>(extraBufferCapacity = 1)
            val choice = AreaFilterChoice(folder.root.resolve("area"))
            val mailbox =
                PostfachViewModel(
                    quelle(core),
                    events,
                    zeigen = { _, _ -> },
                    texts = XmlTexts.GERMAN,
                    rememberArea = choice::set,
                )
            val notified = mutableListOf<String>()
            val screen =
                object : Anzeige {
                    override val erlaubt = true

                    override fun zeigen(
                        gemeldet: Gemeldet,
                        ueberschrift: String,
                        text: String,
                    ) {
                        notified += gemeldet.kontoId
                    }

                    override fun wegnehmen() = Unit
                }
            Postmelder(XmlTexts.GERMAN, Benachrichtigungen(folder.root.resolve("on")), screen, { false }) { null }
                .hoeren(events, backgroundScope)
            testScheduler.runCurrent()
            choose(mailbox, AreaFilter.PRIVATE)
            val message = NewMessage("m", "t", "a@b.example", "Hallo", 1_000)
            events.emit(Event.NewMail("work", "work/INBOX", listOf(message)))
            testScheduler.runCurrent()
            assertEquals(listOf("work"), notified)
            assertEquals(listOf("home", "club"), mailbox.listed())
        }
}
