@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.push

import de.rustymail.app.XmlTexts
import de.rustymail.app.konto
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.core.AccountArea
import de.rustymail.core.AccountSettings
import de.rustymail.core.AuthMethod
import de.rustymail.core.ConnectionSettings
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import de.rustymail.core.MailProtocol
import de.rustymail.core.PushOutcome
import de.rustymail.core.PushServer
import de.rustymail.core.PushTarget
import de.rustymail.core.TlsMode
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class PushesTest {
    @get:Rule val folder = TemporaryFolder()

    private val ntfy = Distributor("io.heckel.ntfy", "ntfy")
    private val other = Distributor("org.example.other", "Other")

    private val accounts = mapOf("j1" to MailProtocol.JMAP, "i1" to MailProtocol.IMAP)
    private var installed = listOf(ntfy)
    private var mayNotify = true
    private var now = 1_000_000_000L
    private val daily = mutableListOf<Boolean>()
    private val later = mutableListOf<Long>()

    /** What the distributors and the mail server were asked, in order. */
    private val asked = mutableListOf<String>()
    private var reachable = true
    private var answers = true
    private var known = true
    private var outcome = PushOutcome.CONFIRMED

    private val core =
        object : CoreInterface by unbenutzterKern() {
            override suspend fun accounts() = accounts.keys.map(::konto)

            override suspend fun accountSettings(accountId: String) = settings(accountId, accounts.getValue(accountId))

            override suspend fun pushServer(accountId: String) = PushServer("key of $accountId").also { reach() }

            override suspend fun pushSubscribe(
                accountId: String,
                deviceId: String,
                target: PushTarget,
            ) {
                reach()
                asked += "subscribe $accountId ${target.url}"
            }

            override suspend fun pushRenew(
                accountId: String,
                deviceId: String,
            ): Boolean {
                reach()
                asked += "renew $accountId"
                return known
            }

            override suspend fun pushUnsubscribe(
                accountId: String,
                deviceId: String,
            ) {
                if (!answers) awaitCancellation()
                reach()
                asked += "unsubscribe $accountId"
            }

            override suspend fun pushReceived(
                accountId: String,
                content: ByteArray,
            ) = outcome.also { asked += "received $accountId" }
        }

    private val distributors =
        object : Distributors {
            override fun installed() = this@PushesTest.installed

            override fun register(
                distributor: String,
                accountId: String,
                vapidKey: String?,
            ) {
                asked += "register $accountId at $distributor with $vapidKey"
            }

            override fun unregister(accountId: String) {
                asked += "unregister $accountId"
            }
        }

    private val timer =
        object : PushTimer {
            override fun daily(on: Boolean) {
                daily += on
            }

            override fun later(delayMs: Long) {
                later += delayMs
            }
        }

    private val store by lazy { PushStore(folder.root) }
    private val pushes by lazy {
        Pushes(quelle(core), store, distributors, XmlTexts.GERMAN, { mayNotify }, timer) { now }
    }

    private fun reach() {
        if (!reachable) throw CoreException.Unreachable("offline")
    }

    private fun target(url: String = "a") = PushTarget(url, "p", "s")

    private fun questions() = asked.toList().also { asked.clear() }

    private suspend fun confirmed() {
        pushes.subscribe("j1", target())
        pushes.received("j1", byteArrayOf())
        asked.clear()
        later.clear()
    }

    @Test
    fun only_accounts_whose_server_can_push_get_an_address() =
        runTest {
            assertTrue(pushes.refresh())
            assertEquals(listOf("register j1 at io.heckel.ntfy with key of j1"), questions())
            assertEquals(listOf(true), daily)
            val state = pushes.state.value
            assertEquals(ntfy, state.distributor)
            assertTrue(state.jmap && state.imap)
        }

    @Test
    fun without_distributor_or_permission_or_switched_off_nothing_happens() =
        runTest {
            installed = emptyList()
            pushes.refresh()
            assertNull(pushes.state.value.distributor)
            // Several and none chosen: the person decides.
            installed = listOf(ntfy, other)
            pushes.refresh()
            installed = listOf(ntfy)
            mayNotify = false
            pushes.refresh()
            mayNotify = true
            pushes.switch(false)
            pushes.subscribe("j1", target())
            pushes.received("j1", byteArrayOf())
            assertEquals(emptyList<String>(), questions())
            assertFalse(true in daily)
            // Counter-proof: the same with everything in place.
            pushes.switch(true)
            assertEquals(1, questions().size)
        }

    /** Subscribing again would void the verification that is on its way. */
    @Test
    fun the_same_address_twice_is_subscribed_once() =
        runTest {
            pushes.subscribe("j1", target())
            pushes.subscribe("j1", target())
            assertEquals(listOf("subscribe j1 a"), questions())
            pushes.subscribe("j1", target("b"))
            assertEquals(listOf("subscribe j1 b"), questions())
        }

    @Test
    fun a_missing_verification_is_asked_for_again_ever_more_patiently() =
        runTest {
            pushes.subscribe("j1", target())
            assertEquals(listOf(2 * MINUTE), later)
            now += 2 * MINUTE - 1
            pushes.refresh()
            assertEquals(emptyList<String>(), questions().filter { it.startsWith("register") })
            now += 1
            pushes.refresh()
            assertEquals(1, questions().size)
            pushes.subscribe("j1", target())
            assertEquals(listOf("subscribe j1 a"), questions())
            assertEquals(listOf(2 * MINUTE, 4 * MINUTE), later)
            // Confirmed: no more asking.
            pushes.received("j1", byteArrayOf())
            questions()
            now += HOUR
            pushes.refresh()
            assertEquals(emptyList<String>(), questions())
        }

    /** ntfy without the battery exemption: everything looks fine, and nothing comes. */
    @Test
    fun when_nothing_arrives_the_settings_say_so_until_it_does() =
        runTest {
            pushes.subscribe("j1", target())
            pushes.refresh()
            assertNull("one may get lost", pushes.state.value.problem)
            now += 2 * MINUTE
            pushes.subscribe("j1", target())
            assertTrue(
                pushes.state.value.problem
                    .orEmpty()
                    .startsWith("Über ntfy kommt nichts an."),
            )
            pushes.refresh()
            assertNotEquals(null, pushes.state.value.problem)
            pushes.received("j1", byteArrayOf())
            assertNull(pushes.state.value.problem)
        }

    @Test
    fun opening_the_app_shortens_the_wait_but_not_below_two_minutes() =
        runTest {
            repeat(4) {
                pushes.subscribe("j1", target())
                now += HOUR
            }
            pushes.subscribe("j1", target())
            questions()
            now += 2 * MINUTE - 1
            pushes.opened()
            assertEquals(emptyList<String>(), questions())
            now += 1
            // Counter-proof: without opening it would still wait.
            pushes.refresh()
            assertEquals(emptyList<String>(), questions())
            pushes.opened()
            assertEquals(listOf("register j1 at io.heckel.ntfy with key of j1"), questions())
            pushes.subscribe("j1", target())
            assertEquals(listOf("subscribe j1 a"), questions())
            assertEquals(6, store.subscription("j1")?.unconfirmed)
        }

    /** A ring is no verification. */
    @Test
    fun only_the_verification_confirms() =
        runTest {
            pushes.subscribe("j1", target())
            outcome = PushOutcome.SYNCED
            pushes.received("j1", byteArrayOf())
            assertEquals(1, store.subscription("j1")?.unconfirmed)
            outcome = PushOutcome.CONFIRMED
            pushes.received("j1", byteArrayOf())
            assertEquals(0, store.subscription("j1")?.unconfirmed)
        }

    @Test
    fun the_subscription_is_extended_daily_and_made_anew_when_the_server_lost_it() =
        runTest {
            confirmed()
            now += 19 * HOUR
            pushes.refresh()
            assertEquals(emptyList<String>(), questions())
            now += HOUR
            pushes.refresh()
            assertEquals(listOf("renew j1"), questions())
            pushes.refresh()
            assertEquals(emptyList<String>(), questions())

            known = false
            now += 20 * HOUR
            pushes.refresh()
            assertEquals(listOf("renew j1", "register j1 at io.heckel.ntfy with key of j1"), questions())
            pushes.subscribe("j1", target())
            assertEquals(listOf("subscribe j1 a"), questions())
        }

    @Test
    fun switched_off_the_server_stops_and_without_network_it_is_tried_again() =
        runTest {
            confirmed()
            reachable = false
            pushes.switch(false)
            assertEquals(setOf("j1"), store.subscribed())
            assertEquals(true, daily.last())
            questions()

            reachable = true
            assertTrue(pushes.refresh())
            assertEquals(listOf("unregister j1", "unsubscribe j1"), questions())
            assertEquals(emptySet<String>(), store.subscribed())
            pushes.refresh()
            assertEquals(false, daily.last())
            assertEquals(emptyList<String>(), questions())
        }

    @Test
    fun unreachable_is_reported_so_that_the_job_comes_again() =
        runTest {
            reachable = false
            assertFalse(pushes.refresh())
        }

    @Test
    fun before_removal_the_server_forgets_the_phone() =
        runTest {
            confirmed()
            pushes.beforeRemoval("j1")
            assertEquals(listOf("unsubscribe j1", "unregister j1"), questions())
            pushes.beforeRemoval("i1")
            assertEquals(emptyList<String>(), questions())
        }

    @Test
    fun a_silent_server_does_not_hold_up_the_removal() =
        runTest {
            confirmed()
            answers = false
            pushes.beforeRemoval("j1")
            assertEquals(5_000L, testScheduler.currentTime)
            assertEquals(emptySet<String>(), store.subscribed())
        }

    /** A new signature must not cost the push; another server must learn of it. */
    @Test
    fun after_editing_only_a_server_that_does_not_know_the_phone_is_subscribed_anew() =
        runTest {
            confirmed()
            pushes.edited("j1")
            assertEquals(listOf("renew j1"), questions())
            known = false
            pushes.edited("j1")
            assertEquals(listOf("renew j1", "register j1 at io.heckel.ntfy with key of j1"), questions())
        }

    @Test
    fun another_distributor_gets_the_accounts() =
        runTest {
            confirmed()
            installed = listOf(ntfy, other)
            pushes.choose(other.packageName)
            assertEquals(listOf("unregister j1", "register j1 at org.example.other with key of j1"), questions())
            assertEquals(other, pushes.state.value.distributor)
        }

    @Test
    fun a_refusing_distributor_is_named() =
        runTest {
            pushes.refused()
            assertTrue(
                pushes.state.value.problem
                    .orEmpty()
                    .startsWith("ntfy hat keine Push-Adresse vergeben."),
            )
            pushes.subscribe("j1", target())
            assertNull(pushes.state.value.problem)
        }

    @Test
    fun what_is_remembered_survives_a_restart() {
        val first = store.deviceId
        store.on = false
        store.distributor = "x"
        store.remember("j1", Subscription(5, -7, 2))
        val again = PushStore(folder.root)
        assertEquals(first, again.deviceId)
        assertFalse(again.on)
        assertEquals("x", again.distributor)
        assertEquals(Subscription(5, -7, 2), again.subscription("j1"))
        assertNotEquals(first, PushStore(folder.newFolder()).deviceId)
    }

    private companion object {
        const val MINUTE = 60_000L
        const val HOUR = 60 * MINUTE

        fun settings(
            id: String,
            protocol: MailProtocol,
        ) = AccountSettings(
            id = id,
            label = id,
            address = "$id@localhost",
            senderName = null,
            protocol = protocol,
            connection =
                ConnectionSettings("localhost", 443u, id, TlsMode.TLS, null, AuthMethod.PASSWORD, null, null, null),
            signature = null,
            area = AccountArea.PRIVATE,
        )
    }
}
