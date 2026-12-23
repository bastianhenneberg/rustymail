package de.rustymail.app.lesen

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import de.rustymail.app.R
import de.rustymail.core.RemoteContentPermission

/**
 * Über einer Mail mit fremden Bildern. Sie verraten dem Absender, dass und
 * wann die Mail offen war: erst fragen — es sei denn, er ist freigegeben.
 */
@Composable
internal fun Bilderleiste(
    nachrichtId: String,
    bilder: Bilderquelle,
) {
    val erlaubt by bilder.erlaubt.collectAsStateWithLifecycle()
    val alle by bilder.stand.collectAsStateWithLifecycle()
    val absender = alle[nachrichtId]?.sender.orEmpty()
    val freigabe = alle[nachrichtId]?.permission ?: RemoteContentPermission.NOT_ALLOWED
    if (nachrichtId !in erlaubt) {
        Leiste(
            when (freigabe) {
                RemoteContentPermission.UNVERIFIED -> {
                    stringResource(R.string.sender_not_verified_images_off, absender)
                }

                else -> {
                    stringResource(R.string.images_blocked)
                }
            },
        ) {
            TextButton(onClick = { bilder.erlauben(nachrichtId) }) { Text(stringResource(R.string.load_images)) }
            if (freigabe == RemoteContentPermission.NOT_ALLOWED && absender.isNotEmpty()) {
                TextButton(onClick = { bilder.freigeben(absender, immer = true) }) {
                    Text(stringResource(R.string.always_load_from, absender))
                }
            }
        }
    } else if (freigabe == RemoteContentPermission.ALLOWED) {
        Leiste(stringResource(R.string.images_load_automatically_from, absender)) {
            TextButton(onClick = { bilder.freigeben(absender, immer = false) }) {
                Text(stringResource(R.string.stop_loading_automatically))
            }
        }
    }
}

@Composable
private fun Leiste(
    text: String,
    knoepfe: @Composable () -> Unit,
) {
    Surface(color = MaterialTheme.colorScheme.secondaryContainer, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(start = 4.dp, end = 4.dp, top = 8.dp)) {
            Text(
                text,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.padding(horizontal = 12.dp),
            )
            FlowRow { knoepfe() }
        }
    }
}
