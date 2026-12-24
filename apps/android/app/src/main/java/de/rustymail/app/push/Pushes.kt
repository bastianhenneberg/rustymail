package de.rustymail.app.push

import de.rustymail.app.R
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.ui.Texts
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import de.rustymail.core.MailProtocol
import de.rustymail.core.PushOutcome
import de.rustymail.core.PushTarget
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withTimeoutOrNull

/** What the settings show about push. */
data class PushState(
    val on: Boolean = true,
    val installed: List<Distributor> = emptyList(),
    /** The one that forwards; `null`: none there, or several and none chosen. */
    val distributor: Distributor? = null,
    /** Whether any account's server can push (JMAP), and whether any cannot (IMAP). */
    val jmap: Boolean = false,
    val imap: Boolean = false,
    /** Why it does not work although everything is chosen. */
    val problem: String? = null,
)

/** Calls [Pushes.refresh] later, also while the app is closed. In the tests a fake. */
interface PushTimer {
    /** Once a day from now on, or no longer. */
    fun daily(on: Boolean)

    /** Once, after so many milliseconds. */
    fun later(delayMs: Long)
}

/**
 * New mail while the app is closed. The mail server rings at an address of
 * the distributor, the distributor wakes the app, the app syncs.
 *
 * [refresh] brings everything to where it should be, whatever the state
 * before: it registers what is missing, extends what would run out, and
 * removes at the server what is no longer wanted. It is called whenever
 * something changes, when the app comes to the front, and once a day.
 */
@Suppress("TooManyFunctions", "LongParameterList") // One state behind one lock; tests replace what is around.
class Pushes(
    private val source: KernQuelle,
    private val store: PushStore,
    private val distributors: Distributors,
    private val texts: Texts,
    /** Whether new mail may notify at all (switch and Android's permission). */
    private val mayNotify: () -> Boolean,
    private val timer: PushTimer,
    private val now: () -> Long = System::currentTimeMillis,
) {
    private val lock = Mutex()
    private val flow = MutableStateFlow(PushState())
    val state: StateFlow<PushState> = flow.asStateFlow()

    private val wanted: Boolean get() = store.on && mayNotify() && distributor() != null

    suspend fun switch(on: Boolean) {
        store.on = on
        refresh()
    }

    suspend fun choose(packageName: String) {
        // The addresses belong to the old one.
        lock.withLock {
            if (store.distributor != packageName) store.subscribed().forEach(distributors::unregister)
            store.distributor = packageName
        }
        refresh(anew = true)
    }

    /**
     * `false`: something could not be reached; try again later. [anew]: also
     * accounts that seem fine get a new address.
     */
    suspend fun refresh(anew: Boolean = false): Boolean =
        lock.withLock {
            try {
                val core = source.kern()
                val accounts = core.accounts().map { it.id }
                val jmap = accounts.filter { core.accountSettings(it).protocol == MailProtocol.JMAP }
                show(jmap = jmap.isNotEmpty(), imap = jmap.size < accounts.size)
                (store.subscribed() - accounts.toSet()).forEach(::drop)
                val active = wanted
                timer.daily(if (active) jmap.isNotEmpty() else store.subscribed().isNotEmpty())
                if (active) {
                    jmap.map { id -> each { keep(core, id, anew) } }.all { it }
                } else {
                    store.subscribed().map { id -> each { end(core, id) } }.all { it }
                }
            } catch (_: CoreException) {
                false
            }
        }

    /** The distributor gave an address: the mail server learns it. Throws what the core throws. */
    suspend fun subscribe(
        accountId: String,
        target: PushTarget,
    ) = lock.withLock {
        // Switched off in the meantime.
        if (!wanted) return@withLock
        // Asked twice, the distributor gives the same address twice. Subscribing
        // again would void the verification that is already on its way.
        val before = store.subscription(accountId)
        if (before != null && before.target == target.hashCode() && now() < before.dueAt) return@withLock
        source.kern().pushSubscribe(accountId, store.deviceId, target)
        val attempt = (before?.unconfirmed ?: 0) + 1
        store.remember(accountId, Subscription(now(), target.hashCode(), attempt))
        remind()
        flow.update { it.copy(problem = silence()) }
    }

    /**
     * The app is in front. Perhaps the person has just put the distributor
     * right: do not wait hours for the next attempt.
     */
    suspend fun opened(): Boolean {
        lock.withLock {
            store.subscribed().forEach { id -> store.subscription(id)?.let { store.remember(id, it.impatient(now())) } }
        }
        return refresh()
    }

    /** What arrived for the account, decrypted. Throws what the core throws. */
    suspend fun received(
        accountId: String,
        content: ByteArray,
    ) {
        if (!wanted) return
        val outcome = source.kern().pushReceived(accountId, content)
        if (outcome != PushOutcome.CONFIRMED) return
        store.subscription(accountId)?.let { store.remember(accountId, it.copy(since = now(), unconfirmed = 0)) }
        flow.update { it.copy(problem = silence()) }
        remind()
    }

    /** The distributor gave no address, and says it is up to the person. */
    fun refused() {
        val label = distributor()?.label ?: return
        flow.update { it.copy(problem = texts.get(R.string.push_distributor_refused, label)) }
    }

    /** What the mail server or the core says against it. */
    fun failed(error: CoreException) = flow.update { it.copy(problem = texts.coreError(error)) }

    /** The distributor dropped the address; the next [refresh] asks for a new one. */
    fun lost(accountId: String) = store.forget(accountId)

    /**
     * The account was edited and may talk to another server now. That one is
     * asked: if it knows the subscription, nothing changes.
     */
    suspend fun edited(accountId: String) {
        lock.withLock {
            val before = store.subscription(accountId)
            if (before?.unconfirmed == 0) store.remember(accountId, before.copy(since = 0)) else store.forget(accountId)
        }
        refresh()
    }

    /**
     * Before the account is removed, while the login still exists. A server
     * that does not answer holds nothing up: its subscription runs out.
     */
    suspend fun beforeRemoval(accountId: String) =
        lock.withLock {
            if (accountId in store.subscribed()) {
                withTimeoutOrNull(REMOVAL_PATIENCE_MS) {
                    each { source.kern().pushUnsubscribe(accountId, store.deviceId) }
                }
                drop(accountId)
            }
        }

    private suspend fun keep(
        core: CoreInterface,
        accountId: String,
        anew: Boolean,
    ) {
        if (!anew && store.subscription(accountId)?.let { fine(core, accountId, it) } == true) return
        val server = core.pushServer(accountId) ?: return
        distributor()?.let { distributors.register(it.packageName, accountId, server.vapidKey) }
    }

    /** Whether the subscription needs nothing, or has just been extended. */
    private suspend fun fine(
        core: CoreInterface,
        accountId: String,
        subscription: Subscription,
    ): Boolean {
        if (now() < subscription.dueAt) return true
        val extended = subscription.unconfirmed == 0 && core.pushRenew(accountId, store.deviceId)
        if (extended) store.remember(accountId, subscription.copy(since = now()))
        return extended
    }

    /** Comes back when the first of the missing verifications is due. */
    private fun remind() {
        store
            .subscribed()
            .mapNotNull(store::subscription)
            .filter { it.unconfirmed > 0 }
            .map { it.dueAt - now() }
            .filter { it > 0 }
            .minOrNull()
            ?.let(timer::later)
    }

    /** First the server, and only then forget it: without an answer the next [refresh] tries again. */
    private suspend fun end(
        core: CoreInterface,
        accountId: String,
    ) {
        distributors.unregister(accountId)
        core.pushUnsubscribe(accountId, store.deviceId)
        store.forget(accountId)
    }

    private fun drop(accountId: String) {
        distributors.unregister(accountId)
        store.forget(accountId)
    }

    /** One account that fails does not hold up the others. */
    private suspend fun each(step: suspend () -> Unit): Boolean =
        try {
            step()
            true
        } catch (_: CoreException.Unreachable) {
            false
        } catch (error: CoreException) {
            failed(error)
            true
        }

    /** The chosen one while it is installed; without a choice the only one there is. */
    private fun distributor(): Distributor? {
        val installed = distributors.installed()
        return installed.firstOrNull { it.packageName == store.distributor } ?: installed.singleOrNull()
    }

    private fun show(
        jmap: Boolean,
        imap: Boolean,
    ) = flow.update {
        PushState(store.on, distributors.installed(), distributor(), jmap, imap, silence())
    }

    /**
     * What to do when the verification stayed away more than once. Usually
     * Android keeps the distributor from running: ntfy without the exemption
     * from battery optimization gets no connection (measured on API 36).
     */
    private fun silence(): String? {
        val silent = store.subscribed().any { (store.subscription(it)?.unconfirmed ?: 0) > 1 }
        return distributor()?.takeIf { silent }?.let { texts.get(R.string.push_nothing_arrives, it.label) }
    }

    private companion object {
        const val REMOVAL_PATIENCE_MS = 5_000L
    }
}
