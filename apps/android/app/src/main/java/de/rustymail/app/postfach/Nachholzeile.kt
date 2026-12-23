package de.rustymail.app.postfach

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import de.rustymail.app.R

private val HOLEN = R.string.fetch_older
private val NOCHMAL = R.string.retry
private val OFFLINE = R.string.offline_older_on_server

/**
 * Ruft [mehr], sobald [amEnde] gilt, und nach jeder Änderung der Liste wieder.
 *
 * `LaunchedEffect(amEnde, …) { if (amEnde) … }` genügt nicht: Beim schnellen
 * Wischen war [amEnde] im Augenblick des Effekts falsch und vor der nächsten
 * Komposition wieder wahr. Kein Schlüssel änderte sich, und die Ladezeile
 * drehte sich, ohne dass jemand holte (so auf dem Emulator gefunden).
 */
@Composable
internal fun AmEndeWeiter(
    amEnde: () -> Boolean,
    zustand: PostfachZustand,
    mehr: () -> Unit,
) {
    LaunchedEffect(zustand.zeilen.size, zustand.weitereMarke, zustand.nachschub, zustand.laedt) {
        snapshotFlow(amEnde).collect { if (it) mehr() }
    }
}

/** Unter der letzten Zeile: was noch kommt, oder dass nichts mehr kommt. */
@Composable
internal fun Endzeile(
    ende: Listenende,
    nachschub: Nachschub,
    holen: () -> Unit,
) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        when (ende) {
            Listenende.LAEDT -> {
                Laedt()
            }

            Listenende.ALLES -> {
                Leise(stringResource(R.string.no_older_mails))
            }

            Listenende.KNOPF -> {
                TextButton(onClick = holen) { Text(stringResource(HOLEN)) }
            }

            Listenende.OFFLINE -> {
                Leise(stringResource(OFFLINE))
                TextButton(onClick = holen) { Text(stringResource(NOCHMAL)) }
            }

            Listenende.FEHLER -> {
                Grund(nachschub)
                TextButton(onClick = holen) { Text(stringResource(NOCHMAL)) }
            }
        }
    }
}

/** Über der Liste, wenn sie gefiltert oder anders sortiert ist und deshalb nicht von allein nachholt. */
@Composable
internal fun Nachholhinweis(
    nachschub: Nachschub,
    holen: () -> Unit,
) {
    when (nachschub) {
        Nachschub.Laeuft -> {
            Laedt(Modifier.padding(vertical = 12.dp))
        }

        Nachschub.Offline -> {
            Leise(stringResource(OFFLINE))
            TextButton(onClick = holen) { Text(stringResource(NOCHMAL)) }
        }

        is Nachschub.Gescheitert -> {
            Grund(nachschub)
            TextButton(onClick = holen) { Text(stringResource(NOCHMAL)) }
        }

        Nachschub.Wartet, Nachschub.Bereit, Nachschub.AufKnopfdruck -> {
            Leise(stringResource(R.string.only_mails_on_device))
            TextButton(onClick = holen) { Text(stringResource(HOLEN)) }
        }
    }
}

@Composable
private fun Laedt(modifier: Modifier = Modifier) {
    Row(
        modifier,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
        Leise(stringResource(R.string.fetching_older))
    }
}

@Composable
private fun Grund(nachschub: Nachschub) {
    if (nachschub !is Nachschub.Gescheitert) return
    Text(
        stringResource(R.string.not_fetched, nachschub.grund),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.error,
        textAlign = TextAlign.Center,
    )
}

@Composable
private fun Leise(text: String) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}
