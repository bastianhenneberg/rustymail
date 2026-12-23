package de.rustymail.app.schreiben

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.InputChip
import androidx.compose.material3.InputChipDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.lesen.groesse
import de.rustymail.app.ui.Symbole
import de.rustymail.app.ui.attachmentRead
import de.rustymail.app.ui.texts
import de.rustymail.core.AttachmentInfo
import de.rustymail.core.DraftFile
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The paperclip: the system's file picker, several files at once. Reading them runs on IO. */
@Composable
internal fun AttachButton(
    enabled: Boolean,
    attach: (List<DraftFile>) -> Unit,
    io: CoroutineDispatcher = Dispatchers.IO,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val pick =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
            if (uris.isNotEmpty()) {
                scope.launch {
                    attach(withContext(io) { uris.mapNotNull { attachmentRead(context, it) } })
                }
            }
        }
    IconButton(onClick = { pick.launch(arrayOf("*/*")) }, enabled = enabled) {
        Icon(Symbole.Anhang, contentDescription = stringResource(R.string.attach))
    }
}

/** What goes with the mail, below the subject; the cross takes one away again. */
@Composable
internal fun AttachmentChips(
    attachments: List<AttachmentInfo>,
    remove: (String) -> Unit,
) {
    val texts = texts()
    FlowRow(
        Modifier.padding(bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        attachments.forEach { anhang ->
            InputChip(
                selected = false,
                onClick = {},
                label = {
                    Text(
                        "${anhang.fileName} · ${groesse(texts, anhang.size)}",
                        maxLines = 1,
                        overflow = TextOverflow.MiddleEllipsis,
                        modifier = Modifier.widthIn(max = 240.dp),
                    )
                },
                leadingIcon = {
                    Icon(Symbole.Anhang, contentDescription = null, Modifier.size(InputChipDefaults.IconSize))
                },
                trailingIcon = {
                    IconButton(onClick = { remove(anhang.id) }, modifier = Modifier.size(24.dp)) {
                        Icon(
                            Icons.Filled.Close,
                            contentDescription = stringResource(R.string.remove_item, anhang.fileName),
                            modifier = Modifier.size(InputChipDefaults.IconSize),
                        )
                    }
                },
            )
        }
    }
}
