package de.rustymail.app.lesen

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.BottomAppBar
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.rustymail.app.postfach.Ordnerwahl
import de.rustymail.app.ui.SchlummerMenue
import de.rustymail.app.ui.Symbole
import de.rustymail.app.ui.langeZeit
import de.rustymail.app.ui.zusatzfarben
import de.rustymail.kern.Adresse
import de.rustymail.kern.Koerper
import de.rustymail.kern.NachrichtAnsicht
import de.rustymail.kern.Schreibart

@Composable
fun GespraechScreen(
    betreff: String,
    zustand: GespraechZustand,
    aktionen: GespraechAktionen,
    bilder: Bilderquelle,
) {
    val leiste = remember { SnackbarHostState() }
    var verweis: String? by remember { mutableStateOf(null) }
    zustand.meldung?.let { meldung ->
        LaunchedEffect(meldung) {
            leiste.showSnackbar(meldung)
            aktionen.meldungGezeigt()
        }
    }
    Scaffold(
        topBar = { Kopfleiste(betreff, zustand, aktionen) },
        bottomBar = { zustand.nachrichten.lastOrNull()?.let { Antwortleiste(it, aktionen) } },
        snackbarHost = { SnackbarHost(leiste) },
    ) { innen ->
        if (zustand.laedt) LinearProgressIndicator(Modifier.padding(innen).fillMaxWidth())
        LazyColumn(Modifier.padding(innen).fillMaxSize()) {
            itemsIndexed(zustand.nachrichten, key = { _, nachricht -> nachricht.id }) { stelle, nachricht ->
                if (stelle > 0) HorizontalDivider()
                Nachricht(nachricht, bilder) { verweis = it }
            }
        }
    }
    verweis?.let { LinkRueckfrage(it) { verweis = null } }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Kopfleiste(
    betreff: String,
    zustand: GespraechZustand,
    aktionen: GespraechAktionen,
) {
    val markiert = zustand.markiert
    var menue by remember { mutableStateOf(false) }
    var schlummern by remember { mutableStateOf(false) }
    var ordnerWahl by remember { mutableStateOf(false) }
    TopAppBar(
        title = { Text(betreff, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        navigationIcon = {
            IconButton(onClick = aktionen::zurueck) {
                Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Zurück")
            }
        },
        actions = {
            IconButton(onClick = aktionen::markieren) {
                Icon(
                    Icons.Filled.Star,
                    contentDescription = if (markiert) "Markierung entfernen" else "Markieren",
                    tint = if (markiert) zusatzfarben.stern else MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            IconButton(onClick = aktionen::archivieren) { Icon(Symbole.Archiv, contentDescription = "Archivieren") }
            IconButton(onClick = aktionen::loeschen) { Icon(Icons.Filled.Delete, contentDescription = "Löschen") }
            Box {
                IconButton(onClick = { schlummern = true }) { Icon(Symbole.Wecker, contentDescription = "Schlummern") }
                SchlummerMenue(schlummern, { schlummern = false }, aktionen::schlummern)
            }
            IconButton(onClick = { menue = true }) { Icon(Icons.Filled.MoreVert, contentDescription = "Mehr") }
            DropdownMenu(expanded = menue, onDismissRequest = { menue = false }) {
                DropdownMenuItem(text = { Text("Verschieben…") }, onClick = {
                    menue = false
                    aktionen.ordnerHolen()
                    ordnerWahl = true
                })
                DropdownMenuItem(text = { Text("Als ungelesen markieren") }, onClick = {
                    menue = false
                    aktionen.ungelesen()
                })
            }
        },
    )
    if (ordnerWahl && zustand.ordner.isNotEmpty()) {
        // Der eigene Ordner ist schon herausgenommen (GespraechViewModel.ordnerHolen).
        Ordnerwahl(zustand.ordner, aktuell = null, { ordnerWahl = false }) {
            aktionen.verschieben(it)
        }
    }
}

/** Antworten, allen antworten, weiterleiten — jeweils auf die letzte Nachricht. */
@Composable
private fun Antwortleiste(
    letzte: NachrichtAnsicht,
    aktionen: GespraechAktionen,
) {
    BottomAppBar {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
            for ((art, beschriftung) in ANTWORTARTEN) {
                TextButton(onClick = { aktionen.schreiben(art, letzte) }) { Text(beschriftung) }
            }
        }
    }
}

private val ANTWORTARTEN =
    listOf(
        Schreibart.ANTWORTEN to "Antworten",
        Schreibart.ALLEN_ANTWORTEN to "Allen antworten",
        Schreibart.WEITERLEITEN to "Weiterleiten",
    )

/**
 * Ein Link verlässt die App erst nach Rückfrage, mit dem Ziel vor Augen — und
 * nur zu Web und Mail. Alles andere (`intent:`, `file:` …) bleibt ohne
 * Rückfrage ungeöffnet, wie unter iOS.
 */
@Composable
internal fun LinkRueckfrage(
    ziel: String,
    schliessen: () -> Unit,
) {
    if (!Abschottung.oeffenbar(ziel)) {
        LaunchedEffect(ziel) { schliessen() }
        return
    }
    val oeffner = LocalUriHandler.current
    AlertDialog(
        onDismissRequest = schliessen,
        title = { Text("Link öffnen?") },
        text = { Text(ziel) },
        confirmButton = {
            TextButton(onClick = {
                schliessen()
                oeffner.openUri(ziel)
            }) { Text("Öffnen") }
        },
        dismissButton = { TextButton(onClick = schliessen) { Text("Abbrechen") } },
    )
}

/**
 * Eine Nachricht: der Kopf mit Abstand, darunter die Mail randlos — wie auf
 * dem Desktop. HTML erscheint sofort im Original; „Schlichte Ansicht" zeigt
 * stattdessen das flache Dokument des Kerns.
 */
@Composable
private fun Nachricht(
    nachricht: NachrichtAnsicht,
    bilder: Bilderquelle,
    verweis: (String) -> Unit,
) {
    var schlicht by rememberSaveable { mutableStateOf(false) }
    val html = (nachricht.koerper as? Koerper.Html)?.html?.takeIf { it.isNotBlank() }
    Column(Modifier.fillMaxWidth()) {
        Nachrichtenkopf(nachricht) {
            if (html != null) {
                TextButton(onClick = { schlicht = !schlicht }) {
                    Text(if (schlicht) "Originalansicht" else "Schlichte Ansicht")
                }
            }
        }
        if (html == null || schlicht) {
            Box(Modifier.padding(horizontal = 16.dp).padding(bottom = 16.dp)) {
                Koerperansicht(nachricht.koerper, verweis)
            }
        } else {
            Originalblatt(
                html,
                nachricht.id,
                bilder,
                versagt = { schlicht = true },
                verweis = verweis,
            )
        }
    }
}

/** Absender, Empfänger, Datum mit [umschalter] daneben, Anhänge. */
@Composable
private fun Nachrichtenkopf(
    nachricht: NachrichtAnsicht,
    umschalter: @Composable () -> Unit,
) {
    val gedaempft = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.padding(start = 16.dp, end = 4.dp, top = 12.dp, bottom = 8.dp)) {
        Text(name(nachricht.von), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
        val an = (nachricht.an + nachricht.kopie).joinToString(", ") { name(it) }
        if (an.isNotEmpty()) {
            Text(
                "an $an",
                style = MaterialTheme.typography.bodySmall,
                color = gedaempft,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                langeZeit(nachricht.gesendetAm),
                style = MaterialTheme.typography.bodySmall,
                color = gedaempft,
                modifier = Modifier.weight(1f),
            )
            umschalter()
        }
        nachricht.anhaenge.forEach { anhang ->
            Text(
                "📎 ${anhang.dateiname} (${groesse(anhang.groesse)})",
                style = MaterialTheme.typography.bodyMedium,
                color = gedaempft,
            )
        }
    }
}

internal fun name(adresse: Adresse): String = adresse.name?.takeIf { it.isNotBlank() } ?: adresse.adresse

/** „12 KB", „3,4 MB" — für die Anhangsliste. */
internal fun groesse(bytes: ULong): String {
    val kb = bytes.toDouble() / KIBI
    return when {
        kb < 1 -> "$bytes B"
        kb < KIBI -> "${kb.toInt()} KB"
        else -> "%.1f MB".format(java.util.Locale.GERMANY, kb / KIBI)
    }
}

private const val KIBI = 1024.0
