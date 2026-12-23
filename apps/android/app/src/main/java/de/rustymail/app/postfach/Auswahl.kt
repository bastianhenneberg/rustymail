package de.rustymail.app.postfach

import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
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
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxDefaults
import androidx.compose.material3.SwipeToDismissBoxState
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.dp
import de.rustymail.app.kern.Ziel
import de.rustymail.app.ui.SchlummerMenue
import de.rustymail.app.ui.Symbole
import de.rustymail.kern.OrdnerAnsicht
import de.rustymail.kern.Ordnerrolle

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
        title = { Text("${zustand.auswahl.size} ausgewählt") },
        navigationIcon = {
            IconButton(onClick = aktionen::auswahlAufheben) {
                Icon(Icons.Filled.Close, contentDescription = "Auswahl aufheben")
            }
        },
        actions = {
            if (zustand.istEntwuerfe) {
                IconButton(onClick = { verwerfen = true }) {
                    Icon(Icons.Filled.Delete, contentDescription = "Verwerfen")
                }
            } else {
                // As in Android's mail apps: the frequent ones as icons, the rest behind ⋮.
                IconButton(onClick = { aktionen.wegraeumen(gewaehlt, Ziel.ARCHIV) }) {
                    Icon(Symbole.Archiv, contentDescription = "Archivieren")
                }
                IconButton(onClick = { aktionen.wegraeumen(gewaehlt, Ziel.PAPIERKORB) }) {
                    Icon(Icons.Filled.Delete, contentDescription = "Löschen")
                }
                ReadToggle(zustand, gewaehlt, aktionen)
                Box {
                    IconButton(onClick = { mehr = true }) {
                        Icon(Icons.Filled.MoreVert, contentDescription = "Mehr")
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
        Ordnerwahl(zustand.ordner, zustand.ordnerId, { ordnerWahl = false }) { aktionen.verschieben(gewaehlt, it) }
    }
    if (verwerfen) {
        AlertDialog(
            onDismissRequest = { verwerfen = false },
            title = { Text(if (gewaehlt.size == 1) "Entwurf verwerfen?" else "${gewaehlt.size} Entwürfe verwerfen?") },
            text = { Text("Verworfene Entwürfe sind weg, auch beim Server.") },
            confirmButton = {
                TextButton(onClick = {
                    verwerfen = false
                    aktionen.entwuerfeVerwerfen(gewaehlt)
                }) { Text("Verwerfen") }
            },
            dismissButton = { TextButton(onClick = { verwerfen = false }) { Text("Abbrechen") } },
        )
    }
}

/** Unread among the chosen: set them seen (open envelope); otherwise set all unread. */
@Composable
private fun ReadToggle(
    zustand: PostfachZustand,
    gewaehlt: List<String>,
    aktionen: PostfachAktionen,
) {
    val anyUnread = zustand.zeilen.any { it.threadId in zustand.auswahl && it.ungelesen }
    IconButton(onClick = { aktionen.setSeen(gewaehlt, seen = anyUnread) }) {
        if (anyUnread) {
            Icon(Icons.Outlined.MailOutline, contentDescription = "Als gelesen markieren")
        } else {
            Icon(Icons.Filled.Email, contentDescription = "Als ungelesen markieren")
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
    val allFlagged = zeilen.all { it.markiert }
    // In the spam folder itself „Als Spam" would move nowhere.
    val spam = zustand.spamFolder?.takeIf { it.id != zustand.ordnerId }
    val eintrag = @Composable { text: String, tun: () -> Unit ->
        DropdownMenuItem(text = { Text(text) }, onClick = {
            schliessen()
            tun()
        })
    }
    DropdownMenu(expanded = offen, onDismissRequest = schliessen) {
        eintrag(if (allFlagged) "Markierung entfernen" else "Markieren") { aktionen.setFlagged(gewaehlt, !allFlagged) }
        eintrag("Schlummern …") { weiter(Weiter.SCHLUMMERN) }
        eintrag("Verschieben …") { weiter(Weiter.VERSCHIEBEN) }
        if (spam != null) eintrag("Als Spam") { aktionen.verschieben(gewaehlt, spam.id) }
    }
}

/** Wohin verschieben: jeder Ordner des Kontos ausser dem gezeigten und den Entwürfen. */
@Composable
internal fun Ordnerwahl(
    ordner: List<OrdnerAnsicht>,
    aktuell: String?,
    schliessen: () -> Unit,
    waehlen: (String) -> Unit,
) {
    AlertDialog(
        onDismissRequest = schliessen,
        title = { Text("Verschieben nach") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                ordner.filter { it.id != aktuell && it.rolle != Ordnerrolle.ENTWUERFE }.forEach { ziel ->
                    Text(
                        ziel.beschriftung,
                        style = MaterialTheme.typography.bodyLarge,
                        modifier =
                            Modifier
                                .fillMaxWidth()
                                .combinedClickable(onClick = {
                                    schliessen()
                                    waehlen(ziel.id)
                                })
                                .padding(vertical = 12.dp),
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = schliessen) { Text("Abbrechen") } },
    )
}

/** Nach rechts ins Archiv, nach links in den Papierkorb — mit Rückgängig in der Leiste. */
@Composable
internal fun Wischbar(
    threadId: String,
    aktionen: PostfachAktionen,
    inhalt: @Composable () -> Unit,
) {
    // Nicht rememberSwipeToDismissBoxState: Das ist rememberSaveable, und die Liste hebt
    // es je Schlüssel auf. Kommt ein Gespräch nach „Rückgängig" zurück, stünde es noch auf
    // „weggewischt" — und ginge gleich wieder ins Archiv.
    val schwelle = SwipeToDismissBoxDefaults.positionalThreshold
    val zustand = remember(threadId) { SwipeToDismissBoxState(SwipeToDismissBoxValue.Settled, schwelle) }
    SwipeToDismissBox(
        state = zustand,
        backgroundContent = {
            val (farbe, symbol, text, rechts) =
                when (zustand.dismissDirection) {
                    SwipeToDismissBoxValue.EndToStart -> {
                        Hintergrund(MaterialTheme.colorScheme.errorContainer, Icons.Filled.Delete, "Löschen", true)
                    }

                    else -> {
                        Hintergrund(MaterialTheme.colorScheme.tertiaryContainer, Symbole.Archiv, "Archivieren", false)
                    }
                }
            Row(
                Modifier.fillMaxSize().background(farbe).padding(horizontal = 24.dp),
                horizontalArrangement = if (rechts) Arrangement.End else Arrangement.Start,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(symbol, contentDescription = text)
            }
        },
        onDismiss = { richtung ->
            when (richtung) {
                SwipeToDismissBoxValue.StartToEnd -> aktionen.wegraeumen(listOf(threadId), Ziel.ARCHIV)
                SwipeToDismissBoxValue.EndToStart -> aktionen.wegraeumen(listOf(threadId), Ziel.PAPIERKORB)
                SwipeToDismissBoxValue.Settled -> Unit
            }
        },
    ) { inhalt() }
}

private data class Hintergrund(
    val farbe: androidx.compose.ui.graphics.Color,
    val symbol: ImageVector,
    val text: String,
    val rechts: Boolean,
)
