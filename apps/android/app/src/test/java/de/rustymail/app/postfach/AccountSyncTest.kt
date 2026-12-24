@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.postfach

import de.rustymail.app.Hauptthread
import de.rustymail.app.XmlTexts
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

/** "Jetzt abgleichen" at an account (#11907). */
class AccountSyncTest {
    @get:Rule val main = Hauptthread()

    private val state = MutableStateFlow(PostfachZustand())
    private val pressed = mutableListOf<String>()
    private val done = mutableListOf<String>()
    private var server = CompletableDeferred<Unit>()

    private val core =
        object : CoreInterface by unbenutzterKern() {
            override suspend fun syncAccount(accountId: String) {
                pressed += accountId
                server.await()
            }
        }

    private fun sync(scope: CoroutineScope) = AccountSync(state, quelle(core), scope, XmlTexts.GERMAN) { done += it }

    @Test
    fun it_runs_once_until_it_is_done() =
        runTest(main.dispatcher) {
            val sync = sync(this)
            sync.press("k1")
            sync.press("k1")
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("k1"), pressed)
            assertEquals(setOf("k1"), state.value.syncingAccounts)

            server.complete(Unit)
            testScheduler.advanceUntilIdle()
            assertEquals(emptySet<String>(), state.value.syncingAccounts)
            assertEquals(listOf("k1"), done)
        }

    @Test
    fun a_failure_stays_at_its_account_until_a_sync_works() =
        runTest(main.dispatcher) {
            val sync = sync(this)
            server.completeExceptionally(CoreException.Unreachable("aus"))
            sync.press("k1")
            testScheduler.advanceUntilIdle()
            // The core's sentence needs its native library; here the error's name stands in.
            assertEquals(mapOf("k1" to "Unreachable"), state.value.syncFailures)
            assertEquals(emptySet<String>(), state.value.syncingAccounts)
            assertEquals(emptyList<String>(), done)

            sync.synced("k2")
            assertEquals(setOf("k1"), state.value.syncFailures.keys)
            sync.synced("k1")
            assertEquals(emptyMap<String, String>(), state.value.syncFailures)

            sync.press("k1")
            testScheduler.advanceUntilIdle()
            server = CompletableDeferred()
            sync.press("k1")
            // A new press starts without the old reason.
            assertEquals(emptyMap<String, String>(), state.value.syncFailures)
            server.complete(Unit)
        }
}
