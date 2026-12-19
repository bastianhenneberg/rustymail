package de.rustymail.app.suche

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import de.rustymail.app.ui.Absenderkreis
import de.rustymail.app.ui.kurzeZeit
import de.rustymail.app.ui.zusatzfarben
import de.rustymail.kern.Suchtreffer
import de.rustymail.kern.Textstueck

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SucheScreen(
    zustand: SucheZustand,
    aktionen: SucheAktionen,
) {
    val fokus = remember { FocusRequester() }
    LaunchedEffect(Unit) { fokus.requestFocus() }
    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = {
                    IconButton(onClick = aktionen::zurueck) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Zurück")
                    }
                },
                title = {
                    TextField(
                        value = zustand.abfrage,
                        onValueChange = aktionen::eingeben,
                        placeholder = { Text("In der Post suchen") },
                        singleLine = true,
                        // Die Suchtaste der Tastatur heisst: auch beim Server.
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                        keyboardActions = KeyboardActions(onSearch = { aktionen.aufDemServerSuchen() }),
                        colors =
                            TextFieldDefaults.colors(
                                focusedContainerColor = Color.Transparent,
                                unfocusedContainerColor = Color.Transparent,
                            ),
                        modifier = Modifier.fillMaxWidth().focusRequester(fokus),
                    )
                },
            )
        },
    ) { innen ->
        Column(Modifier.padding(innen).fillMaxSize()) {
            if (zustand.sucht) LinearProgressIndicator(Modifier.fillMaxWidth())
            zustand.meldung?.let {
                Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(16.dp))
            }
            if (zustand.nichtsGefunden) {
                Text(
                    if (zustand.nurLokal) {
                        "Nichts gefunden in der Post auf diesem Gerät."
                    } else {
                        "Nichts gefunden, auch nicht auf dem Server."
                    },
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(16.dp),
                )
            }
            LazyColumn(Modifier.fillMaxSize()) {
                items(zustand.treffer, key = { it.ordnerId + "/" + it.zeile.threadId }) { treffer ->
                    Treffer(treffer) { aktionen.oeffnen(treffer) }
                    HorizontalDivider()
                }
                if (zustand.abfrage.isNotBlank() && !zustand.sucht) {
                    item(key = "server") { Serversuche(zustand, aktionen::aufDemServerSuchen) }
                }
            }
        }
    }
}

/** Unter den Treffern: der Knopf für die Suche beim Server, oder was sie ergab. */
@Composable
private fun Serversuche(
    zustand: SucheZustand,
    suchen: () -> Unit,
) {
    val leise = MaterialTheme.colorScheme.onSurfaceVariant
    val rand = Modifier.fillMaxWidth().padding(16.dp)
    when {
        zustand.suchtAufDemServer -> {
            Column(rand) {
                Text("Suche auf dem Server …", color = leise)
                LinearProgressIndicator(Modifier.fillMaxWidth().padding(top = 8.dp))
            }
        }

        zustand.nurLokal -> {
            OutlinedButton(onClick = suchen, modifier = rand) { Text("Auch auf dem Server suchen") }
        }

        zustand.nichtDurchsucht.isEmpty() -> {
            Text("Auch auf dem Server gesucht.", color = leise, modifier = rand)
        }

        else -> {
            // Die Kennung ist „Konto/Pfad“; der Pfad ist, was jemand kennt.
            val ordner = zustand.nichtDurchsucht.joinToString(", ") { it.substringAfter('/') }
            Text("Auch auf dem Server gesucht — nicht in $ordner.", color = leise, modifier = rand)
        }
    }
}

@Composable
private fun Treffer(
    treffer: Suchtreffer,
    oeffnen: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = oeffnen).padding(horizontal = 16.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Absenderkreis(treffer.zeile.absenderbild)
        Column(Modifier.weight(1f)) {
            Row {
                Text(
                    treffer.zeile.beteiligte.joinToString(", "),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Text(
                    kurzeZeit(treffer.zeile.letzteNachrichtAm),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Text(
                hervorgehoben(treffer.betreff),
                style = MaterialTheme.typography.bodyMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (treffer.ausschnitt.isNotEmpty()) {
                Text(
                    hervorgehoben(treffer.ausschnitt),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(
                treffer.ordnerPfad,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.primary,
            )
        }
    }
}

/** Die Stücke des Kerns, Treffer fett — keine Zeichenpositionen über die Grenze. */
@Composable
private fun hervorgehoben(stuecke: List<Textstueck>): AnnotatedString {
    val stil = zusatzfarben.treffer.copy(fontWeight = FontWeight.Bold)
    return buildAnnotatedString {
        stuecke.forEach { stueck ->
            if (stueck.hervorgehoben) {
                withStyle(stil) { append(stueck.text) }
            } else {
                append(stueck.text)
            }
        }
    }
}
