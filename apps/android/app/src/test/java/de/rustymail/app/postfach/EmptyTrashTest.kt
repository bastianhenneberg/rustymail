@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.postfach

import de.rustymail.app.Hauptthread
import de.rustymail.app.XmlTexts
import de.rustymail.app.kern.Quittung
import de.rustymail.app.ordner
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import de.rustymail.core.EmptiedTrash
import de.rustymail.core.Event
import de.rustymail.core.FolderRole
import de.rustymail.core.MoveReceipt
import de.rustymail.core.TrashContents
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test

/** „Papierkorb leeren“ (#12027). */
class EmptyTrashTest {
    @get:Rule val main = Hauptthread()

    private val trash = ordner("Trash", FolderRole.OTHER)
    private val state =
        MutableStateFlow(
            PostfachZustand(
                kontoId = "k1",
                ordner = listOf(trash),
                ordnerId = trash.id,
                trashFolder = trash,
            ),
        )
    private val counted = mutableListOf<String>()
    private val emptied = mutableListOf<TrashContents>()
    private var reloaded = 0
    private var contents = TrashContents("k1/Trash", 450u, listOf("7", "8"), 1u)
    private var server = CompletableDeferred<EmptiedTrash>()

    private val core =
        object : CoreInterface by unbenutzterKern() {
            override suspend fun trashContents(folderId: String): TrashContents {
                counted += folderId
                return contents
            }

            override suspend fun emptyTrash(contents: TrashContents): EmptiedTrash {
                emptied += contents
                return server.await()
            }
        }

    private fun emptying(scope: CoroutineScope) = EmptyTrash(state, quelle(core), scope, XmlTexts.GERMAN) { reloaded++ }

    @Test
    fun what_was_counted_is_deleted_and_nothing_before_the_yes() =
        runTest(main.dispatcher) {
            val emptying = emptying(this)
            emptying.ask()
            testScheduler.advanceUntilIdle()
            assertEquals(TrashStep.Asking(contents), state.value.trashStep)
            assertEquals(emptyList<TrashContents>(), emptied)

            emptying.confirm()
            testScheduler.advanceUntilIdle()
            emptying.take(Event.TrashProgress("k2/Trash", 9u, 9u))
            assertEquals(TrashStep.Running("k1/Trash", 0u, 450u), state.value.trashStep)
            emptying.take(Event.TrashProgress("k1/Trash", 200u, 450u))
            assertEquals(TrashStep.Running("k1/Trash", 200u, 450u), state.value.trashStep)
            // Running: neither a second question nor a way out by leaving the folder.
            emptying.ask()
            assertEquals(state.value.trashStep, state.value.trashStep.folderLeft())

            server.complete(EmptiedTrash(450u, 0u, null))
            testScheduler.advanceUntilIdle()
            assertEquals(listOf(contents), emptied)
            assertEquals(listOf("k1/Trash"), counted)
            assertEquals("Papierkorb geleert.", state.value.meldung)
            assertEquals(TrashStep.Idle, state.value.trashStep)
            assertEquals(1, reloaded)
        }

    @Test
    fun cancelling_deletes_nothing() =
        runTest(main.dispatcher) {
            val emptying = emptying(this)
            emptying.ask()
            testScheduler.advanceUntilIdle()
            emptying.cancel()
            emptying.confirm()
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<TrashContents>(), emptied)
            assertEquals(TrashStep.Idle, state.value.trashStep)
        }

    @Test
    fun an_empty_trash_and_another_folder_ask_nothing() =
        runTest(main.dispatcher) {
            val emptying = emptying(this)
            contents = contents.copy(count = 0u, serverIds = emptyList())
            emptying.ask()
            testScheduler.advanceUntilIdle()
            assertEquals("Der Papierkorb ist schon leer.", state.value.meldung)
            assertEquals(TrashStep.Idle, state.value.trashStep)

            state.value = state.value.copy(ordnerId = "k1/INBOX")
            emptying.ask()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("k1/Trash"), counted)
        }

    @Test
    fun the_outcome_says_what_is_left_and_why() =
        runTest(main.dispatcher) {
            val emptying = emptying(this)
            emptying.ask()
            testScheduler.advanceUntilIdle()
            server.complete(EmptiedTrash(450u, 150u, "Leitung weg."))
            emptying.confirm()
            testScheduler.advanceUntilIdle()
            assertEquals(
                "Papierkorb nicht ganz geleert, noch da: 150 (von 450). Leitung weg.",
                state.value.meldung,
            )

            server = CompletableDeferred()
            server.completeExceptionally(CoreException.InvalidInput("Kein Netz."))
            emptying.ask()
            testScheduler.advanceUntilIdle()
            emptying.confirm()
            testScheduler.advanceUntilIdle()
            assertEquals("Papierkorb nicht geleert, es wurde nichts gelöscht. Kein Netz.", state.value.meldung)
        }

    @Test
    fun undo_goes_only_for_what_was_deleted_into_this_trash() =
        runTest(main.dispatcher) {
            fun receipt(to: String) = Quittung("weg", MoveReceipt("k1/INBOX", to, 1u, listOf("<m@x>"), 0u, null, false))
            val emptying = emptying(this)
            server.complete(EmptiedTrash(450u, 0u, null))
            state.value = state.value.copy(quittung = receipt("k1/Archive"))
            emptying.ask()
            testScheduler.advanceUntilIdle()
            emptying.confirm()
            assertEquals(receipt("k1/Archive"), state.value.quittung)
            testScheduler.advanceUntilIdle()

            state.value = state.value.copy(quittung = receipt("k1/Trash"))
            emptying.ask()
            testScheduler.advanceUntilIdle()
            emptying.confirm()
            assertNull(state.value.quittung)
        }
}
