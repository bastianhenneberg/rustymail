package de.rustymail.app.aktualisierung

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import de.rustymail.app.R

/**
 * Nennt die neuere [fassung] und zeigt, wie weit sie ist. „Aktualisieren“ lädt
 * sie und übergibt sie an Android. Darf die App noch nichts installieren
 * ([darf]), führt der Knopf einmal in die Einstellung des Systems und macht
 * nach der Rückkehr von selbst weiter.
 *
 * Android beendet die App, wenn sie das Recht bekommt (gemessen mit
 * Android 11). Die Rückkehr kommt trotzdem an: Der Schlüssel des Starters
 * übersteht das Ende, und er meldet sich wieder an, sobald der Hinweis
 * wieder da ist.
 */
@Composable
fun Aktualisierungshinweis(
    fassung: Fassung,
    stand: Installationsstand,
    darf: () -> Boolean,
    starten: () -> Unit,
    abbrechen: () -> Unit,
) {
    var erklaeren by rememberSaveable { mutableStateOf(false) }
    var verweigert by rememberSaveable { mutableStateOf(false) }
    val weiter = {
        verweigert = !darf()
        if (!verweigert) starten()
    }
    val einstellung =
        rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { weiter() }
    val paket = LocalContext.current.packageName
    val ohneRecht = stringResource(R.string.update_not_allowed_yet)

    Hinweiszeile(
        fassung = fassung,
        stand = if (verweigert) Installationsstand.Gescheitert(ohneRecht) else stand,
        aktualisieren = { if (darf()) weiter() else erklaeren = true },
        abbrechen = abbrechen,
    )
    if (erklaeren) {
        Erklaerung(
            zu = { erklaeren = false },
            zurEinstellung = {
                erklaeren = false
                try {
                    einstellung.launch(
                        Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.fromParts("package", paket, null)),
                    )
                } catch (_: ActivityNotFoundException) {
                    verweigert = true
                }
            },
        )
    }
}

@Composable
private fun Hinweiszeile(
    fassung: Fassung,
    stand: Installationsstand,
    aktualisieren: () -> Unit,
    abbrechen: () -> Unit,
) {
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(
                    stringResource(R.string.new_version, fassung.toString()),
                    style = MaterialTheme.typography.bodyMedium,
                )
                Standzeile(stand)
            }
            when (stand) {
                is Installationsstand.Laedt, Installationsstand.BeiAndroid -> {
                    TextButton(onClick = abbrechen) { Text(stringResource(R.string.cancel)) }
                }

                is Installationsstand.Gescheitert, Installationsstand.Ruht -> {
                    TextButton(onClick = aktualisieren) { Text(stringResource(R.string.update_action)) }
                }
            }
        }
        if (stand is Installationsstand.Laedt) {
            LinearProgressIndicator(progress = { stand.prozent / HUNDERT }, modifier = Modifier.fillMaxWidth())
        }
    }
}

@Composable
private fun Standzeile(stand: Installationsstand) {
    val farben = MaterialTheme.colorScheme
    val (text, farbe) =
        when (stand) {
            Installationsstand.Ruht -> {
                return
            }

            is Installationsstand.Laedt -> {
                stringResource(R.string.update_loading_percent, stand.prozent) to farben.onSurfaceVariant
            }

            Installationsstand.BeiAndroid -> {
                stringResource(R.string.update_waiting_for_confirmation) to farben.onSurfaceVariant
            }

            is Installationsstand.Gescheitert -> {
                stand.meldung to farben.error
            }
        }
    Text(text, style = MaterialTheme.typography.bodySmall, color = farbe)
}

@Composable
private fun Erklaerung(
    zu: () -> Unit,
    zurEinstellung: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = zu,
        title = { Text(stringResource(R.string.allow_installing)) },
        text = {
            Text(stringResource(R.string.allow_installing_explained))
        },
        confirmButton = { TextButton(onClick = zurEinstellung) { Text(stringResource(R.string.to_the_setting)) } },
        dismissButton = { TextButton(onClick = zu) { Text(stringResource(R.string.not_now)) } },
    )
}

private const val HUNDERT = 100f
