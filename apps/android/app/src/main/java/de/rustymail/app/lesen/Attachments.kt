package de.rustymail.app.lesen

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Share
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import de.rustymail.app.R
import de.rustymail.app.kern.AttachmentPlace
import de.rustymail.app.ui.Symbole
import de.rustymail.app.ui.texts
import de.rustymail.core.AttachmentInfo
import de.rustymail.core.MessageInfo

/** The attachments, if [place] is the one chosen in the settings. */
@Composable
internal fun AttachmentsAt(
    place: AttachmentPlace,
    message: MessageInfo,
    tools: MessageTools,
    modifier: Modifier = Modifier,
) {
    if (tools.place != place || message.attachments.isEmpty()) return
    Attachments(message.attachments, tools.attachments, tools.busy, modifier)
}

/** Tap opens, the arrow shares — as in Android's own mail apps. */
@Composable
private fun Attachments(
    anhaenge: List<AttachmentInfo>,
    actions: AttachmentActions,
    busy: String?,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier.padding(start = CONTENT_START, end = 16.dp, bottom = 8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        anhaenge.forEach { anhang ->
            OutlinedCard(onClick = { actions.openAttachment(anhang) }, modifier = Modifier.fillMaxWidth()) {
                Row(Modifier.padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (busy == anhang.id) {
                        CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                    } else {
                        Icon(Symbole.Anhang, contentDescription = null, modifier = Modifier.size(20.dp))
                    }
                    Column(Modifier.weight(1f).padding(horizontal = 12.dp, vertical = 8.dp)) {
                        Text(
                            anhang.fileName,
                            style = MaterialTheme.typography.bodyMedium,
                            maxLines = 1,
                            overflow = TextOverflow.MiddleEllipsis,
                        )
                        Text(
                            groesse(texts(), anhang.size),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    IconButton(onClick = { actions.shareAttachment(anhang) }) {
                        Icon(
                            Icons.Filled.Share,
                            contentDescription = stringResource(R.string.share_file, anhang.fileName),
                        )
                    }
                }
            }
        }
    }
}

/**
 * Hands [handover] to another app: only that app may read the file, and only
 * through this grant. Returns `false` when no app opens this kind of file.
 */
internal fun startHandover(
    context: Context,
    handover: Handover,
): Boolean {
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.attachments", handover.file)
    val intent =
        if (handover.share) {
            Intent(Intent.ACTION_SEND)
                .setType(handover.mediaType)
                .putExtra(Intent.EXTRA_STREAM, uri)
                .apply { clipData = ClipData.newRawUri(handover.file.name, uri) }
        } else {
            Intent(Intent.ACTION_VIEW).setDataAndType(uri, handover.mediaType)
        }.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    return try {
        context.startActivity(if (handover.share) Intent.createChooser(intent, null) else intent)
        true
    } catch (_: ActivityNotFoundException) {
        false
    }
}
