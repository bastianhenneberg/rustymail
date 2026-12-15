package de.rustymail.app.einrichten

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import de.rustymail.kern.Protokoll

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EinrichtenScreen(
    zustand: EinrichtenZustand,
    aktionen: EinrichtenAktionen,
) {
    var anbieterHinweis: String? by remember { mutableStateOf(null) }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Konto einrichten") },
                navigationIcon = {
                    aktionen.zurueck?.let { zurueck ->
                        IconButton(onClick = zurueck) {
                            Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Zurück")
                        }
                    }
                },
            )
        },
    ) { innen ->
        Column(
            Modifier
                .padding(innen)
                .fillMaxSize()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Anbieter { anbieterHinweis = it }
            HorizontalDivider()
            Text("Mit Server und Passwort", style = MaterialTheme.typography.titleMedium)
            Kontofelder(zustand.formular, passwortBeschriftung = "Passwort", aendern = aktionen::aendern)
            zustand.meldung?.let {
                Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
            }
            Button(
                onClick = aktionen::anlegen,
                enabled = !zustand.laeuft,
                modifier = Modifier.fillMaxWidth(),
            ) {
                if (zustand.laeuft) {
                    CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                } else {
                    Text("Prüfen und anlegen")
                }
            }
        }
    }
    anbieterHinweis?.let { AnbieterHinweis(it) { anbieterHinweis = null } }
}

/** Google und Microsoft: noch Platzhalter, sie erklären nur. */
@Composable
private fun Anbieter(gewaehlt: (String) -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (anbieter in listOf("Google", "Microsoft")) {
            OutlinedButton(onClick = { gewaehlt(anbieter) }, modifier = Modifier.weight(1f)) {
                Text("Mit $anbieter")
            }
        }
    }
}

@Composable
private fun AnbieterHinweis(
    anbieter: String,
    schliessen: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = schliessen,
        confirmButton = { TextButton(onClick = schliessen) { Text("Verstanden") } },
        title = { Text("Anmeldung mit $anbieter") },
        text = {
            Text(
                "Die Anmeldung über $anbieter kommt in einem späteren Schritt: Die App öffnet dann " +
                    "die Anmeldeseite im Browser und nimmt die Rückkehr über eine eigene Adresse " +
                    "entgegen. Bis dahin geht es mit Server und Passwort — bei $anbieter mit einem " +
                    "App-Passwort, sofern das Konto es erlaubt.",
            )
        },
    )
}

/** Die Felder eines Kontos — beim Einrichten und beim Bearbeiten dieselben. */
@Composable
internal fun Kontofelder(
    formular: Kontoformular,
    passwortBeschriftung: String,
    aendern: ((Kontoformular) -> Kontoformular) -> Unit,
) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for ((protokoll, name) in listOf(Protokoll.IMAP to "IMAP und SMTP", Protokoll.JMAP to "JMAP")) {
            FilterChip(
                selected = formular.protokoll == protokoll,
                onClick = { aendern { protokollWechseln(it, protokoll) } },
                label = { Text(name) },
            )
        }
    }
    Feld("E-Mail-Adresse", formular.adresse, art = Feldart.ADRESSE) { wert ->
        aendern { it.copy(adresse = wert) }
    }
    Feld(passwortBeschriftung, formular.passwort, art = Feldart.PASSWORT) { wert ->
        aendern { it.copy(passwort = wert) }
    }
    Feld("Name im Absender (freiwillig)", formular.absendername) { wert ->
        aendern { it.copy(absendername = wert) }
    }
    Feld("Benutzername (leer: die Adresse)", formular.benutzer) { wert ->
        aendern { it.copy(benutzer = wert) }
    }
    val jmap = formular.protokoll == Protokoll.JMAP
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        val server = if (jmap) "Server (JMAP)" else "Posteingang (IMAP)"
        Feld(server, formular.imapHost, Modifier.weight(2f), art = Feldart.SERVER) { wert ->
            aendern { it.copy(imapHost = wert) }
        }
        Feld("Port", formular.imapPort, Modifier.weight(1f), art = Feldart.ZAHL) { wert ->
            aendern { it.copy(imapPort = wert) }
        }
    }
    if (!jmap) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for ((starttls, name) in listOf(false to "TLS (993)", true to "STARTTLS (143)")) {
                FilterChip(
                    selected = leseStarttls(formular) == starttls,
                    onClick = { aendern { leseverschluesselungWaehlen(it, starttls) } },
                    label = { Text(name) },
                )
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Feld("Postausgang (SMTP)", formular.smtpHost, Modifier.weight(2f), art = Feldart.SERVER) { wert ->
                aendern { it.copy(smtpHost = wert) }
            }
            Feld("Port", formular.smtpPort, Modifier.weight(1f), art = Feldart.ZAHL) { wert ->
                aendern { it.copy(smtpPort = wert) }
            }
        }
    }
}

/** Welche Tastatur ein Feld braucht und ob es verdeckt schreibt. */
private enum class Feldart(
    val tastatur: KeyboardType,
) {
    TEXT(KeyboardType.Text),
    ADRESSE(KeyboardType.Email),
    PASSWORT(KeyboardType.Password),
    SERVER(KeyboardType.Uri),
    ZAHL(KeyboardType.Number),
    ;

    val darstellung: VisualTransformation
        get() = if (this == PASSWORT) PasswordVisualTransformation() else VisualTransformation.None
}

@Composable
private fun Feld(
    beschriftung: String,
    wert: String,
    modifier: Modifier = Modifier,
    art: Feldart = Feldart.TEXT,
    neu: (String) -> Unit,
) {
    OutlinedTextField(
        value = wert,
        onValueChange = neu,
        label = { Text(beschriftung) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = art.tastatur, autoCorrectEnabled = false),
        visualTransformation = art.darstellung,
        modifier = modifier.fillMaxWidth(),
    )
}
