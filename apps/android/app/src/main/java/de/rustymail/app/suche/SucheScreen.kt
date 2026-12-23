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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.ui.Absenderkreis
import de.rustymail.app.ui.kurzeZeit
import de.rustymail.app.ui.texts
import de.rustymail.app.ui.zusatzfarben
import de.rustymail.core.SearchHit
import de.rustymail.core.TextPiece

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
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.back))
                    }
                },
                title = {
                    TextField(
                        value = zustand.abfrage,
                        onValueChange = aktionen::eingeben,
                        placeholder = { Text(stringResource(R.string.search_in_mail)) },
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
                        stringResource(R.string.nothing_found_on_device)
                    } else {
                        stringResource(R.string.nothing_found_on_server)
                    },
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(16.dp),
                )
            }
            LazyColumn(Modifier.fillMaxSize()) {
                items(zustand.treffer, key = { it.folderId + "/" + it.row.threadId }) { treffer ->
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
                Text(stringResource(R.string.searching_on_server), color = leise)
                LinearProgressIndicator(Modifier.fillMaxWidth().padding(top = 8.dp))
            }
        }

        zustand.nurLokal -> {
            OutlinedButton(onClick = suchen, modifier = rand) { Text(stringResource(R.string.search_on_server)) }
        }

        zustand.nichtDurchsucht.isEmpty() -> {
            Text(stringResource(R.string.searched_on_server), color = leise, modifier = rand)
        }

        else -> {
            // Die Kennung ist „Konto/Pfad“; der Pfad ist, was jemand kennt.
            val ordner = zustand.nichtDurchsucht.joinToString(", ") { it.substringAfter('/') }
            Text(stringResource(R.string.searched_on_server_except, ordner), color = leise, modifier = rand)
        }
    }
}

@Composable
private fun Treffer(
    treffer: SearchHit,
    oeffnen: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = oeffnen).padding(horizontal = 16.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Absenderkreis(treffer.row.senderAvatar)
        Column(Modifier.weight(1f)) {
            Row {
                Text(
                    treffer.row.participants.joinToString(", "),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Text(
                    kurzeZeit(texts(), treffer.row.lastMessageAt),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Text(
                hervorgehoben(treffer.subject),
                style = MaterialTheme.typography.bodyMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (treffer.snippet.isNotEmpty()) {
                Text(
                    hervorgehoben(treffer.snippet),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(
                treffer.folderPath,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.primary,
            )
        }
    }
}

/** Die Stücke des Kerns, Treffer fett — keine Zeichenpositionen über die Grenze. */
@Composable
private fun hervorgehoben(stuecke: List<TextPiece>): AnnotatedString {
    val stil = zusatzfarben.treffer.copy(fontWeight = FontWeight.Bold)
    return buildAnnotatedString {
        stuecke.forEach { stueck ->
            if (stueck.highlighted) {
                withStyle(stil) { append(stueck.text) }
            } else {
                append(stueck.text)
            }
        }
    }
}
