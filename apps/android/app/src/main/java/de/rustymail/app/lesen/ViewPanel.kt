package de.rustymail.app.lesen

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import de.rustymail.app.R
import de.rustymail.core.MessageInfo
import de.rustymail.core.RemoteContentPermission

/*
 * What can be changed about how one open message is shown (#12048): its
 * remote images, the shortened signature, the folded history, the plain view.
 * All of it sits in one panel behind a button in the header and takes no room
 * until someone opens it. Only blocked images say so in a line of their own.
 */

/** The remote images of a message: whether they load, and what the core says about the sender. */
internal data class RemoteImages(
    val allowed: Boolean,
    val sender: String,
    val permission: RemoteContentPermission,
)

/** `null`: nothing in [html] comes from a foreign server. */
@Composable
internal fun remoteImages(
    html: String?,
    messageId: String,
    source: Bilderquelle,
): RemoteImages? {
    val allowed by source.erlaubt.collectAsStateWithLifecycle()
    val states by source.stand.collectAsStateWithLifecycle()
    val any = remember(html) { html != null && Abschottung.hatFremdes(html) }
    if (!any) return null
    val state = states[messageId]
    return RemoteImages(
        allowed = messageId in allowed,
        sender = state?.sender.orEmpty(),
        permission = state?.permission ?: RemoteContentPermission.NOT_ALLOWED,
    )
}

/** What the panel of one message offers. */
internal data class ViewOptions(
    val message: MessageInfo,
    val stack: Stapel,
    val images: RemoteImages?,
    /** Whether the plain view is on; `null` for a mail that has no other. */
    val plain: Boolean?,
) {
    private val historyOpen = message.id in stack.verlaufOffen

    /** With the history open the mail is shown in full, signature included. */
    val signatureLine: String? =
        message.quoteFold?.let { fold -> fold.signatureLine.takeIf { fold.withoutSignature != null && !historyOpen } }

    val signatureHidden = signatureLine != null && message.id !in stack.signaturOffen
    val history = message.quoteFold?.withoutQuote != null
    val historyHidden = history && !historyOpen

    /** Something of the mail is not on the screen; the button says so by its colour. */
    val shortened = signatureHidden || historyHidden || images?.allowed == false

    /** Loading by itself is worth a row, a single "load" is not once it is done. */
    val imageRow = images != null && (!images.allowed || images.permission == RemoteContentPermission.ALLOWED)
    val any = plain != null || signatureLine != null || history || imageRow
}

/** What the panel does. */
internal class ViewActions(
    val fold: ((Stapel) -> Stapel) -> Unit,
    val images: Bilderquelle,
    val togglePlain: () -> Unit,
)

/** In the header beside the name: no row of its own. */
@Composable
internal fun ViewButton(
    open: Boolean,
    shortened: Boolean,
    toggle: () -> Unit,
) {
    val state = stringResource(if (open) R.string.collapse else R.string.expand)
    IconButton(toggle, Modifier.size(BUTTON).semantics { stateDescription = state }) {
        Icon(
            if (open) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown,
            contentDescription = stringResource(R.string.view_options),
            tint = with(MaterialTheme.colorScheme) { if (shortened) primary else onSurfaceVariant },
        )
    }
}

/**
 * Blocked images, in one narrow line with the way to load them. They tell the
 * sender that and when the mail was open: ask first. Tapping the text opens the
 * panel, where the reason stands in full.
 */
@Composable
internal fun BlockedImages(
    images: RemoteImages,
    load: () -> Unit,
    open: () -> Unit,
) {
    val text =
        when (images.permission) {
            RemoteContentPermission.UNVERIFIED -> R.string.sender_not_verified_short
            else -> R.string.images_blocked_short
        }
    Surface(color = MaterialTheme.colorScheme.secondaryContainer, modifier = Modifier.fillMaxWidth()) {
        Row(
            Modifier.clickable(onClickLabel = stringResource(R.string.expand), onClick = open).padding(start = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                stringResource(text),
                style = MaterialTheme.typography.bodySmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            TextButton(load, Modifier.heightIn(max = LINE)) { Text(stringResource(R.string.load_images)) }
        }
    }
}

/** Everything there is to choose, one below the other. */
@Composable
internal fun ViewPanel(
    options: ViewOptions,
    actions: ViewActions,
) {
    val id = options.message.id
    Surface(color = MaterialTheme.colorScheme.secondaryContainer, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(top = 8.dp)) {
            options.images?.takeIf { options.imageRow }?.let { ImageRow(it, id, actions.images) }
            options.signatureLine?.let { line ->
                PanelRow(
                    stringResource(R.string.signature_as_before, line),
                    stringResource(
                        if (options.signatureHidden) R.string.whole_signature else R.string.shorten_signature,
                    ),
                ) { actions.fold { it.signaturUmklappen(id) } }
            }
            if (options.history) {
                PanelRow(
                    historyText(
                        options.message.quoteFold
                            ?.quotedCount
                            ?.toInt() ?: 0,
                        options.historyHidden,
                    ),
                    stringResource(if (options.historyHidden) R.string.show_history else R.string.hide_history),
                ) { actions.fold { it.verlaufUmklappen(id) } }
            }
            options.plain?.let { plain ->
                TextButton(actions.togglePlain, Modifier.padding(start = 4.dp)) {
                    Text(stringResource(if (plain) R.string.original_view else R.string.plain_view))
                }
            }
        }
    }
}

@Composable
private fun ImageRow(
    images: RemoteImages,
    messageId: String,
    source: Bilderquelle,
) {
    val sender = images.sender
    Text(
        when {
            images.allowed -> {
                stringResource(R.string.images_load_automatically_from, sender)
            }

            images.permission == RemoteContentPermission.UNVERIFIED -> {
                stringResource(R.string.sender_not_verified_images_off, sender)
            }

            else -> {
                stringResource(R.string.images_blocked)
            }
        },
        style = MaterialTheme.typography.bodySmall,
        modifier = Modifier.padding(horizontal = 16.dp),
    )
    FlowRow(Modifier.padding(horizontal = 4.dp)) {
        if (images.allowed) {
            TextButton(onClick = { source.freigeben(sender, immer = false) }) {
                Text(stringResource(R.string.stop_loading_automatically))
            }
        } else {
            TextButton(onClick = { source.erlauben(messageId) }) { Text(stringResource(R.string.load_images)) }
            if (images.permission == RemoteContentPermission.NOT_ALLOWED && sender.isNotEmpty()) {
                TextButton(onClick = { source.freigeben(sender, immer = true) }) {
                    Text(stringResource(R.string.always_load_from, sender))
                }
            }
        }
    }
}

@Composable
private fun historyText(
    quoted: Int,
    hidden: Boolean,
) = if (hidden) {
    pluralStringResource(R.plurals.quoted_hidden, quoted, quoted)
} else {
    stringResource(R.string.history_shown)
}

@Composable
private fun PanelRow(
    text: String,
    button: String,
    act: () -> Unit,
) {
    Row(Modifier.padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(
            text,
            style = MaterialTheme.typography.bodySmall,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        TextButton(onClick = act) { Text(button) }
    }
}

private val BUTTON = 40.dp

/** Of the line with the blocked images. */
private val LINE = 40.dp
