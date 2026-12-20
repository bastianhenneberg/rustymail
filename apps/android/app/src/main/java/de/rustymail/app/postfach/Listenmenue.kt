package de.rustymail.app.postfach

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
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import de.rustymail.app.ui.Symbole
import de.rustymail.kern.Listenfilter
import de.rustymail.kern.Sortierung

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
                contentDescription = "Filtern und sortieren",
                tint = if (zustand.listeInVorgabe) LocalContentColor.current else MaterialTheme.colorScheme.primary,
            )
        }
        DropdownMenu(expanded = offen, onDismissRequest = { offen = false }) {
            Abschnitt("Anzeigen")
            Listenfilter.entries.forEach { filter ->
                Wahl(filterName(filter), filter == zustand.filter) {
                    offen = false
                    if (filter != zustand.filter) aktionen.filtern(filter)
                }
            }
            HorizontalDivider()
            Abschnitt("Sortieren (dieser Ordner)")
            Sortierung.entries.forEach { sortierung ->
                Wahl(sortierungName(sortierung), sortierung == zustand.sortierung) {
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
            if (zustand.filter != Listenfilter.ALLE) {
                Chip(filterName(zustand.filter), "Filter aufheben") { aktionen.filtern(Listenfilter.ALLE) }
            }
            if (zustand.sortierung != Sortierung.NEUESTE_ZUERST) {
                Chip(sortierungName(zustand.sortierung), "Wieder neueste zuerst") {
                    aktionen.sortieren(Sortierung.NEUESTE_ZUERST)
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

/** Was dasteht, wenn die Liste leer ist. */
internal fun leerHinweis(zustand: PostfachZustand): String {
    val ordner = zustand.gewaehlterOrdner?.beschriftung ?: "diesem Ordner"
    return when {
        zustand.istEntwuerfe -> "Keine Entwürfe."
        zustand.filter == Listenfilter.UNGELESEN -> "Keine ungelesenen Mails in $ordner."
        zustand.filter == Listenfilter.MARKIERT -> "Keine markierten Mails in $ordner."
        zustand.filter == Listenfilter.MIT_ANHANG -> "Keine Mails mit Anhang in $ordner."
        else -> "Keine Nachrichten in diesem Ordner."
    }
}

private fun filterName(filter: Listenfilter): String =
    when (filter) {
        Listenfilter.ALLE -> "Alle"
        Listenfilter.UNGELESEN -> "Ungelesen"
        Listenfilter.MARKIERT -> "Markiert"
        Listenfilter.MIT_ANHANG -> "Mit Anhang"
    }

private fun sortierungName(sortierung: Sortierung): String =
    when (sortierung) {
        Sortierung.NEUESTE_ZUERST -> "Neueste zuerst"
        Sortierung.AELTESTE_ZUERST -> "Älteste zuerst"
        Sortierung.ABSENDER -> "Absender A–Z"
    }
