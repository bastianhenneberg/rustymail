package de.rustymail.app.postfach

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.InputChip
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.ui.Symbole
import de.rustymail.core.ListFilter
import de.rustymail.core.SortOrder

/**
 * Filtern und sortieren (#11664): ein Menü in der Kopfleiste. Eingefärbt,
 * solange eines von beiden nicht die Vorgabe ist. Entwürfe sind eine eigene,
 * kurze Liste und haben es nicht.
 */
@Composable
internal fun Listenmenue(
    zustand: PostfachZustand,
    aktionen: PostfachAktionen,
) {
    if (zustand.ordnerId == null || zustand.istEntwuerfe) return
    var offen by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { offen = true }) {
            Icon(
                Symbole.Filtern,
                contentDescription = stringResource(R.string.filter_and_sort),
                tint = if (zustand.listeInVorgabe) LocalContentColor.current else MaterialTheme.colorScheme.primary,
            )
        }
        DropdownMenu(expanded = offen, onDismissRequest = { offen = false }) {
            Abschnitt(stringResource(R.string.show))
            ListFilter.entries.forEach { filter ->
                Wahl(stringResource(filterName(filter)), filter == zustand.filter) {
                    offen = false
                    if (filter != zustand.filter) aktionen.filtern(filter)
                }
            }
            HorizontalDivider()
            Abschnitt(stringResource(R.string.sort_this_folder))
            SortOrder.entries.forEach { sortierung ->
                Wahl(stringResource(sortierungName(sortierung)), sortierung == zustand.sortierung) {
                    offen = false
                    if (sortierung != zustand.sortierung) aktionen.sortieren(sortierung)
                }
            }
        }
    }
}

@Composable
private fun Abschnitt(titel: String) {
    Text(
        titel,
        style = MaterialTheme.typography.labelMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
    )
}

@Composable
private fun Wahl(
    text: String,
    gewaehlt: Boolean,
    waehlen: () -> Unit,
) {
    DropdownMenuItem(
        text = { Text(text) },
        onClick = waehlen,
        trailingIcon = { if (gewaehlt) Icon(Icons.Filled.Check, contentDescription = null) },
        modifier = Modifier.semantics { selected = gewaehlt },
    )
}

/**
 * Über der Liste, jeweils mit X: der aktive Filter und eine Sortierung, die von
 * „Neueste zuerst" abweicht — wer die Wahl vergessen hat, hält die Liste sonst
 * für falsch sortiert. Darunter, was die Liste nicht wissen kann.
 */
@Composable
internal fun Filterleiste(
    zustand: PostfachZustand,
    aktionen: PostfachAktionen,
) {
    if (zustand.listeInVorgabe) return
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (zustand.filter != ListFilter.ALL) {
                Chip(stringResource(filterName(zustand.filter)), stringResource(R.string.clear_filter)) {
                    aktionen.filtern(ListFilter.ALL)
                }
            }
            if (zustand.sortierung != SortOrder.NEWEST_FIRST) {
                Chip(
                    stringResource(sortierungName(zustand.sortierung)),
                    stringResource(R.string.back_to_newest_first),
                ) {
                    aktionen.sortieren(SortOrder.NEWEST_FIRST)
                }
            }
        }
        if (zustand.aeltereBeimServer && !zustand.laedt) {
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                itemVerticalAlignment = Alignment.CenterVertically,
            ) {
                Nachholhinweis(zustand.nachschub, aktionen::aeltereHolen)
            }
        }
    }
}

@Composable
private fun Chip(
    text: String,
    beschreibung: String,
    zuruecknehmen: () -> Unit,
) {
    InputChip(
        selected = true,
        onClick = zuruecknehmen,
        label = { Text(text) },
        trailingIcon = { Icon(Icons.Filled.Close, contentDescription = beschreibung) },
    )
}

/**
 * Was dasteht, wenn die Liste leer ist. The three sentences with a folder end
 * with a period on Android; the shared entries leave it to each app.
 */
@Composable
internal fun leerHinweis(zustand: PostfachZustand): String {
    val ordner = zustand.gewaehlterOrdner?.label ?: stringResource(R.string.this_folder)
    return when {
        zustand.noAccountInArea -> stringResource(R.string.no_account_in_area)
        zustand.istEntwuerfe -> stringResource(R.string.no_drafts)
        zustand.filter == ListFilter.UNREAD -> stringResource(R.string.no_unread_in, ordner) + "."
        zustand.filter == ListFilter.FLAGGED -> stringResource(R.string.no_flagged_in, ordner) + "."
        zustand.filter == ListFilter.WITH_ATTACHMENT -> stringResource(R.string.no_attachments_in, ordner) + "."
        else -> stringResource(R.string.no_messages_in_folder)
    }
}

@StringRes
private fun filterName(filter: ListFilter): Int =
    when (filter) {
        ListFilter.ALL -> R.string.filter_all
        ListFilter.UNREAD -> R.string.filter_unread
        ListFilter.FLAGGED -> R.string.filter_flagged
        ListFilter.WITH_ATTACHMENT -> R.string.filter_with_attachment
    }

@StringRes
private fun sortierungName(sortierung: SortOrder): Int =
    when (sortierung) {
        SortOrder.NEWEST_FIRST -> R.string.sort_newest_first
        SortOrder.OLDEST_FIRST -> R.string.sort_oldest_first
        SortOrder.SENDER -> R.string.sort_sender
    }
