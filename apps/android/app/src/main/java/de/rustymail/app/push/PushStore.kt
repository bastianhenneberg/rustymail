package de.rustymail.app.push

import de.rustymail.app.kern.Wortdatei
import java.io.File
import java.util.UUID

/**
 * A subscription at a mail server. [since]: when it was made or last extended.
 * [target]: tells the address it rings at from another (a hash).
 * [unconfirmed]: `0` once the server's verification came; before that the
 * number of attempts so far.
 */
data class Subscription(
    val since: Long,
    val target: Int,
    val unconfirmed: Int = 0,
) {
    /** When it is to be extended, or the verification has stayed away for too long. */
    val dueAt: Long get() = since + if (unconfirmed > 0) patience(unconfirmed) else EXTEND_AFTER_MS

    /**
     * The same, but due if the verification has been missing for as long as
     * after the first attempt. The number of attempts stays.
     */
    fun impatient(now: Long) = if (unconfirmed > 0 && now - since >= FIRST_PATIENCE_MS) copy(since = 0) else this

    private companion object {
        /** Servers keep a subscription for at least two days (RFC 8620 §7.2), Stalwart for seven. */
        const val EXTEND_AFTER_MS = 20 * 60 * 60 * 1000L
        const val FIRST_PATIENCE_MS = 2 * 60 * 1000L
        const val MAX_DOUBLINGS = 7

        /**
         * How long to wait for the verification of the [attempt]th
         * subscription: 2 minutes, then twice as long each time, up to 4
         * hours. Stalwart sends one per account and minute and may drop the
         * next, so switching off and on again can lose it.
         */
        fun patience(attempt: Int): Long = FIRST_PATIENCE_MS shl (attempt - 1).coerceIn(0, MAX_DOUBLINGS)
    }
}

/**
 * What this phone remembers about push, one word per file like the other
 * settings. Address and keys are not among it: the distributor's library
 * keeps them, and gives them again when asked.
 */
class PushStore(
    directory: File,
) {
    private val switch = Wortdatei(File(directory, "switch"))
    private val chosen = Wortdatei(File(directory, "distributor"))
    private val device = Wortdatei(File(directory, "device"))
    private val accounts = File(directory, "accounts")

    /** Push is on until someone switches it off; without a distributor nothing happens. */
    var on: Boolean
        get() = switch.lesen() != OFF
        set(value) = switch.schreiben(if (value) ON else OFF)

    /** The package of the distributor someone chose, or the only one there was. */
    var distributor: String?
        get() = chosen.lesen()?.ifEmpty { null }
        set(value) = chosen.schreiben(value.orEmpty())

    /** Names this installation at the mail servers; random, says nothing about the phone. */
    val deviceId: String
        get() =
            device.lesen()?.ifEmpty { null }
                ?: "rustymail-${UUID.randomUUID()}".also(device::schreiben)

    /** The accounts whose server has a subscription of this phone, confirmed or not. */
    fun subscribed(): Set<String> =
        accounts
            .list()
            .orEmpty()
            .filterNot { it.endsWith(TEMPORARY) }
            .toSet()

    /** Where the subscription of this account stands, or `null` without one. */
    fun subscription(accountId: String): Subscription? {
        val words = account(accountId).lesen()?.split(' ').orEmpty()
        val since = words.getOrNull(0)?.toLongOrNull()
        val target = words.getOrNull(1)?.toIntOrNull()
        if (since == null || target == null) return null
        return Subscription(since, target, words.getOrNull(2)?.toIntOrNull() ?: 0)
    }

    fun remember(
        accountId: String,
        subscription: Subscription,
    ) = account(accountId).schreiben("${subscription.since} ${subscription.target} ${subscription.unconfirmed}")

    fun forget(accountId: String) {
        File(accounts, accountId).delete()
    }

    private fun account(accountId: String) = Wortdatei(File(accounts, accountId))

    private companion object {
        const val ON = "on"
        const val OFF = "off"

        /** What [Wortdatei] calls the file it writes first. */
        const val TEMPORARY = ".neu" // i18n: keep — file name
    }
}
