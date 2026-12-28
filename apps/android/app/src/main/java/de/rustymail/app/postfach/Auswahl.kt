package de.rustymail.app.postfach

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Email
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.outlined.MailOutline
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.kern.Ziel
import de.rustymail.app.ui.SchlummerMenue
import de.rustymail.app.ui.Symbole

/** Statt der Kopfleiste, solange Gespräche gewählt sind: was mit allen geschehen soll. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun Auswahlleiste(
    zustand: PostfachZustand,
    aktionen: PostfachAktionen,
) {
    val gewaehlt = zustand.zeilen.map { it.threadId }.filter { it in zustand.auswahl }
    var schlummern by remember { mutableStateOf(false) }
    var ordnerWahl by remember { mutableStateOf(false) }
    var verwerfen by remember { mutableStateOf(false) }
    var mehr by remember { mutableStateOf(false) }
    TopAppBar(
        title = { Text(pluralStringResource(R.plurals.selected_count, zustand.auswahl.size, zustand.auswahl.size)) },
        navigationIcon = {
            IconButton(onClick = aktionen::auswahlAufheben) {
                Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.clear_selection))
            }
        },
        actions = {
            if (zustand.istEntwuerfe) {
                IconButton(onClick = { verwerfen = true }) {
                    Icon(Icons.Filled.Delete, contentDescription = stringResource(R.string.discard))
                }
            } else {
                // As in Android's mail apps: the frequent ones as icons, the rest behind ⋮.
                IconButton(onClick = { aktionen.wegraeumen(gewaehlt, Ziel.ARCHIV) }) {
                    Icon(Symbole.Archiv, contentDescription = stringResource(R.string.archive))
                }
                IconButton(onClick = { aktionen.wegraeumen(gewaehlt, Ziel.PAPIERKORB) }) {
                    Icon(Icons.Filled.Delete, contentDescription = stringResource(R.string.delete))
                }
                ReadToggle(zustand, gewaehlt, aktionen)
                Box {
                    IconButton(onClick = { mehr = true }) {
                        Icon(Icons.Filled.MoreVert, contentDescription = stringResource(R.string.more))
                    }
                    Mehrmenue(zustand, mehr, { mehr = false }, aktionen) { was ->
                        when (was) {
                            Weiter.SCHLUMMERN -> schlummern = true
                            Weiter.VERSCHIEBEN -> ordnerWahl = true
                        }
                    }
                    SchlummerMenue(schlummern, { schlummern = false }) { bis -> aktionen.schlummern(gewaehlt, bis) }
                }
            }
        },
    )
    if (ordnerWahl) {
        val places = filingPlaces(zustand.ordner, from = zustand.ordnerId)
        Ordnerwahl(places, { ordnerWahl = false }) { aktionen.verschieben(gewaehlt, it) }
    }
    if (verwerfen) {
        DiscardDraftsDialog(gewaehlt.size, close = { verwerfen = false }) { aktionen.entwuerfeVerwerfen(gewaehlt) }
    }
}

/** Asks before drafts go: discarded drafts are gone, on the server too. */
@Composable
internal fun DiscardDraftsDialog(
    count: Int,
    close: () -> Unit,
    discard: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = close,
        title = {
            Text(
                if (count == 1) {
                    stringResource(R.string.draft_discard_question)
                } else {
                    pluralStringResource(R.plurals.drafts_discard_question, count, count)
                },
            )
        },
        text = { Text(stringResource(R.string.discarded_drafts_are_gone)) },
        confirmButton = {
            TextButton(onClick = {
                close()
                discard()
            }) { Text(stringResource(R.string.discard)) }
        },
        dismissButton = { TextButton(onClick = close) { Text(stringResource(R.string.cancel)) } },
    )
}

/** Unread among the chosen: set them seen (open envelope); otherwise set all unread. */
@Composable
private fun ReadToggle(
    zustand: PostfachZustand,
    gewaehlt: List<String>,
    aktionen: PostfachAktionen,
) {
    val anyUnread = zustand.zeilen.any { it.threadId in zustand.auswahl && it.unread }
    IconButton(onClick = { aktionen.setSeen(gewaehlt, seen = anyUnread) }) {
        if (anyUnread) {
            Icon(Icons.Outlined.MailOutline, contentDescription = stringResource(R.string.mark_read))
        } else {
            Icon(Icons.Filled.Email, contentDescription = stringResource(R.string.mark_unread))
        }
    }
}

/** What opens from the overflow menu in its own dialog or menu. */
private enum class Weiter { SCHLUMMERN, VERSCHIEBEN }

@Composable
private fun Mehrmenue(
    zustand: PostfachZustand,
    offen: Boolean,
    schliessen: () -> Unit,
    aktionen: PostfachAktionen,
    weiter: (Weiter) -> Unit,
) {
    val zeilen = zustand.zeilen.filter { it.threadId in zustand.auswahl }
    val gewaehlt = zeilen.map { it.threadId }
    val allFlagged = zeilen.all { it.flagged }
    // In the spam folder itself „Als Spam" would move nowhere.
    val spam = zustand.spamFolder?.takeIf { it.id != zustand.ordnerId }
    val eintrag = @Composable { text: String, tun: () -> Unit ->
        DropdownMenuItem(text = { Text(text) }, onClick = {
            schliessen()
            tun()
        })
    }
    DropdownMenu(expanded = offen, onDismissRequest = schliessen) {
        eintrag(stringResource(if (allFlagged) R.string.unflag else R.string.flag)) {
            aktionen.setFlagged(gewaehlt, !allFlagged)
        }
        eintrag(stringResource(R.string.snooze_ellipsis)) { weiter(Weiter.SCHLUMMERN) }
        eintrag(stringResource(R.string.move_selected_ellipsis)) { weiter(Weiter.VERSCHIEBEN) }
        if (spam != null) eintrag(stringResource(R.string.mark_spam)) { aktionen.verschieben(gewaehlt, spam.id) }
    }
}

/** Where to move to: the places as a tree, indented as in the drawer. */
@Composable
internal fun Ordnerwahl(
    places: List<FilingPlace>,
    schliessen: () -> Unit,
    waehlen: (String) -> Unit,
) {
    AlertDialog(
        onDismissRequest = schliessen,
        title = { Text(stringResource(R.string.move_to)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                places.forEach { (folder, level, selectable) ->
                    Text(
                        folder.label,
                        style = MaterialTheme.typography.bodyLarge,
                        color = if (selectable) Color.Unspecified else MaterialTheme.colorScheme.outline,
                        modifier =
                            Modifier
                                .fillMaxWidth()
                                .padding(start = INDENT_STEP * level)
                                .combinedClickable(enabled = selectable, onClick = {
                                    schliessen()
                                    waehlen(folder.id)
                                })
                                .padding(vertical = 12.dp),
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = schliessen) { Text(stringResource(R.string.cancel)) } },
    )
}
