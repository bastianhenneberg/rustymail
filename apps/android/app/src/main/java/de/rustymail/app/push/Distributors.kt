package de.rustymail.app.push

import android.content.Context
import android.content.pm.PackageManager
import org.unifiedpush.android.connector.UnifiedPush

/** An app on this phone that receives pushes for others, such as ntfy. */
data class Distributor(
    val packageName: String,
    val label: String,
)

/** The way to the distributors (UnifiedPush). In the tests a fake. */
interface Distributors {
    /** What is installed right now; empty on a phone without one. */
    fun installed(): List<Distributor>

    /**
     * Asks [distributor] for an address for this account. The answer comes to
     * [PushReceiver]; for an account already registered it is the same address
     * again. [vapidKey]: the mail server's key, which some distributors demand.
     */
    fun register(
        distributor: String,
        accountId: String,
        vapidKey: String?,
    )

    /** The account's address is no longer needed. */
    fun unregister(accountId: String)
}

class UnifiedPushDistributors(
    private val context: Context,
) : Distributors {
    override fun installed(): List<Distributor> =
        UnifiedPush.getDistributors(context).map { Distributor(it, label(it)) }

    override fun register(
        distributor: String,
        accountId: String,
        vapidKey: String?,
    ) {
        UnifiedPush.saveDistributor(context, distributor)
        try {
            UnifiedPush.register(context, accountId, vapid = vapidKey)
        } catch (_: UnifiedPush.VapidNotValidException) {
            // The server names a key that is none: most distributors need none.
            UnifiedPush.register(context, accountId)
        }
    }

    override fun unregister(accountId: String) = UnifiedPush.unregister(context, accountId)

    private fun label(packageName: String): String =
        try {
            val packages = context.packageManager
            packages.getApplicationLabel(packages.getApplicationInfo(packageName, 0)).toString()
        } catch (_: PackageManager.NameNotFoundException) {
            packageName
        }
}
