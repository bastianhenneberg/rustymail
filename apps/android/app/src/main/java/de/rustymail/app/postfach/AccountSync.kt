package de.rustymail.app.postfach

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import de.rustymail.app.R
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.ui.Texts
import de.rustymail.core.AccountInfo
import de.rustymail.core.CoreException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * "Jetzt abgleichen" at every account in the drawer (#11907): the core syncs the whole account,
 * the list follows its events. Here is what the button shows: running, or why it failed.
 */
class AccountSync(
    private val state: MutableStateFlow<PostfachZustand>,
    private val source: KernQuelle,
    private val scope: CoroutineScope,
    private val texts: Texts,
    /** The account came through: its folder list may be a different one now. */
    private val done: suspend (accountId: String) -> Unit,
) {
    fun press(accountId: String) {
        // Already running: a second press changes nothing.
        if (accountId in state.value.syncingAccounts) return
        state.update {
            it.copy(
                syncingAccounts = it.syncingAccounts + accountId,
                syncFailures = it.syncFailures - accountId,
            )
        }
        scope.launch {
            val failure =
                try {
                    source.kern().syncAccount(accountId)
                    done(accountId)
                    null
                } catch (error: CoreException) {
                    texts.coreError(error)
                }
            state.update {
                it.copy(
                    syncingAccounts = it.syncingAccounts - accountId,
                    syncFailures = if (failure == null) it.syncFailures else it.syncFailures + (accountId to failure),
                )
            }
        }
    }

    /** A folder of the account came through by itself: the old failure is no longer true. */
    fun synced(accountId: String) = state.update { it.copy(syncFailures = it.syncFailures - accountId) }
}

/** The button at the end of an account row; the icon turns while the account syncs. */
@Composable
internal fun SyncButton(
    account: AccountInfo,
    running: Boolean,
    press: () -> Unit,
) {
    val syncing = stringResource(R.string.syncing)
    IconButton(
        onClick = press,
        enabled = !running,
        modifier = Modifier.semantics { if (running) stateDescription = syncing },
    ) {
        Icon(
            Icons.Filled.Refresh,
            contentDescription = stringResource(R.string.sync_account_now, account.label),
            modifier = if (running) Modifier.turning() else Modifier,
        )
    }
}

@Composable
private fun Modifier.turning(): Modifier {
    val transition = rememberInfiniteTransition(label = "sync") // i18n: keep — name in the animation inspector
    val angle by transition.animateFloat(
        initialValue = 0f,
        targetValue = FULL_TURN,
        animationSpec = infiniteRepeatable(tween(TURN_MS, easing = LinearEasing)),
        label = "angle", // i18n: keep — name in the animation inspector
    )
    // Read while drawing, so that a turn does not compose the row again.
    return graphicsLayer { rotationZ = angle }
}

private const val FULL_TURN = 360f
private const val TURN_MS = 900
