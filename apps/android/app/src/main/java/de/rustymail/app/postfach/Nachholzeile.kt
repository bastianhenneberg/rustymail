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
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

private const val HOLEN = "Ältere vom Server holen"
private const val NOCHMAL = "Erneut versuchen"
private const val OFFLINE = "Offline. Ältere Mails liegen auf dem Server."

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
                Leise("Keine älteren Mails in diesem Ordner.")
            }

            Listenende.KNOPF -> {
                TextButton(onClick = holen) { Text(HOLEN) }
            }

            Listenende.OFFLINE -> {
                Leise(OFFLINE)
                TextButton(onClick = holen) { Text(NOCHMAL) }
            }

            Listenende.FEHLER -> {
                Grund(nachschub)
                TextButton(onClick = holen) { Text(NOCHMAL) }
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
            Leise(OFFLINE)
            TextButton(onClick = holen) { Text(NOCHMAL) }
        }

        is Nachschub.Gescheitert -> {
            Grund(nachschub)
            TextButton(onClick = holen) { Text(NOCHMAL) }
        }

        Nachschub.Wartet, Nachschub.Bereit, Nachschub.AufKnopfdruck -> {
            Leise("Nur Mails auf diesem Gerät.")
            TextButton(onClick = holen) { Text(HOLEN) }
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
        Leise("Ältere Mails werden geholt …")
    }
}

@Composable
private fun Grund(nachschub: Nachschub) {
    if (nachschub !is Nachschub.Gescheitert) return
    Text(
        "Nicht geholt: ${nachschub.grund}",
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.error,
        textAlign = TextAlign.Center,
    )
}

@Composable
private fun Leise(text: String) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}
