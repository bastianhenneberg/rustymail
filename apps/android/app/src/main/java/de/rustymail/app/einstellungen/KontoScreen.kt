package de.rustymail.app.einstellungen

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.einrichten.AreaChoice
import de.rustymail.app.einrichten.Kontofelder
import de.rustymail.app.ui.Hauptknopf
import de.rustymail.app.ui.zusatzfarben

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun KontoScreen(
    zustand: KontoZustand,
    aktionen: KontoAktionen,
) {
    var entfernenFragen by remember { mutableStateOf(false) }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.edit_account)) },
                navigationIcon = {
                    IconButton(onClick = aktionen::zurueck) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.back))
                    }
                },
            )
        },
    ) { innen ->
        val formular = zustand.formular
        if (formular == null) {
            LinearProgressIndicator(Modifier.padding(innen).fillMaxWidth())
            zustand.meldung?.let { Text(it, Modifier.padding(innen).padding(16.dp)) }
            return@Scaffold
        }
        Kontoseite(zustand, aktionen, Modifier.padding(innen)) { entfernenFragen = true }
    }
    if (entfernenFragen) {
        AlertDialog(
            onDismissRequest = { entfernenFragen = false },
            title = { Text(stringResource(R.string.remove_account_question)) },
            text = {
                Text(stringResource(R.string.remove_account_forgets))
            },
            confirmButton = {
                TextButton(onClick = {
                    entfernenFragen = false
                    aktionen.entfernen()
                }) { Text(stringResource(R.string.remove)) }
            },
            dismissButton = {
                TextButton(onClick = { entfernenFragen = false }) { Text(stringResource(R.string.cancel)) }
            },
        )
    }
}

@Composable
private fun Kontoseite(
    zustand: KontoZustand,
    aktionen: KontoAktionen,
    modifier: Modifier,
    entfernenFragen: () -> Unit,
) {
    val formular = zustand.formular ?: return
    Column(
        modifier
            .fillMaxSize()
            .imePadding()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        OutlinedTextField(
            value = zustand.beschriftung,
            onValueChange = aktionen::beschriftungAendern,
            label = { Text(stringResource(R.string.account_name_in_app)) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        AreaChoice(zustand.area, aktionen::chooseArea)
        if (zustand.browseranmeldung) {
            Text(
                stringResource(R.string.signed_in_by_provider),
                style = MaterialTheme.typography.bodyMedium,
            )
        } else {
            Kontofelder(
                formular,
                passwortBeschriftung = stringResource(R.string.new_password_keep),
                aendern = aktionen::aendern,
            )
        }
        Verbindungspruefung(zustand, aktionen::pruefen)
        HorizontalDivider()
        Signaturfelder(zustand, aktionen)
        zustand.meldung?.let {
            Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
        }
        Hauptknopf(onClick = aktionen::speichern, enabled = !zustand.laeuft, modifier = Modifier.fillMaxWidth()) {
            if (zustand.laeuft) {
                CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
            } else {
                Text(stringResource(R.string.save))
            }
        }
        OutlinedButton(
            onClick = { entfernenFragen() },
            enabled = !zustand.laeuft,
            colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error),
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(R.string.remove_account)) }
    }
}

/** „Verbindung prüfen“ und darunter, was dabei herauskam. */
@Composable
private fun Verbindungspruefung(
    zustand: KontoZustand,
    pruefen: () -> Unit,
) {
    OutlinedButton(
        onClick = pruefen,
        enabled = !zustand.prueft && !zustand.laeuft,
        modifier = Modifier.fillMaxWidth(),
    ) {
        if (zustand.prueft) {
            CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
        } else {
            Text(stringResource(R.string.check_connection))
        }
    }
    zustand.pruefung?.let {
        Text(
            it.text,
            color = if (it.gut) zusatzfarben.erfolg else MaterialTheme.colorScheme.error,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}
