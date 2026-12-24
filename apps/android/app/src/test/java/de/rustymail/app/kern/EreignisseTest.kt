package de.rustymail.app.kern

import de.rustymail.core.Event
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class EreignisseTest {
    @Test
    fun a_failure_waits_for_the_mailbox_and_is_shown_once() =
        runTest {
            val events = Ereignisse()
            val refused = Event.Failure("1 Nachricht konnte nicht gelöscht werden")
            // Nobody is on the screen.
            events.onEvent(refused)

            val first = mutableListOf<Event>()
            val screen = launch(UnconfinedTestDispatcher(testScheduler)) { events.forMailbox.toList(first) }
            assertEquals(listOf<Event>(refused), first)
            val synced = Event.SyncFinished("k1", "k1/INBOX", 0u, false)
            events.onEvent(synced)
            events.onEvent(refused)
            assertEquals(listOf(refused, synced, refused), first)
            screen.cancel()

            val second = mutableListOf<Event>()
            val again = launch(UnconfinedTestDispatcher(testScheduler)) { events.forMailbox.toList(second) }
            assertEquals(emptyList<Event>(), second)
            again.cancel()
        }
}
