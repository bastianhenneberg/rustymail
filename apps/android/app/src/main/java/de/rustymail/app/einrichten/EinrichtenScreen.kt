package de.rustymail.app.einrichten

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.os.Bundle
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import de.rustymail.app.R
import de.rustymail.app.ui.Hauptknopf
import de.rustymail.core.MailProtocol
import de.rustymail.core.Provider

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EinrichtenScreen(
    zustand: EinrichtenZustand,
    aktionen: EinrichtenAktionen,
) {
    val kontext = LocalContext.current
    zustand.browserOeffnen?.let { adresse ->
        LaunchedEffect(adresse) { aktionen.browserGeoeffnet(fehlt = !anmeldeseiteOeffnen(kontext, adresse)) }
    }
    Scaffold(topBar = { SetupTopBar(aktionen.zurueck) }) { innen ->
        Column(
            Modifier
                .padding(innen)
                .fillMaxSize()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // First, because it applies to both ways below.
            AreaChoice(zustand.area, aktionen::chooseArea)
            HorizontalDivider()
            val imBrowser = zustand.imBrowser
            if (imBrowser == null) {
                AnbieterKnoepfe(gesperrt = zustand.laeuft, gewaehlt = aktionen::mitAnbieter)
            } else {
                ImBrowser(imBrowser, aktionen)
            }
            zustand.anbieterMeldung?.let {
                Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
            }
            HorizontalDivider()
            Text(stringResource(R.string.with_server_and_password), style = MaterialTheme.typography.titleMedium)
            Kontofelder(
                zustand.formular,
                passwortBeschriftung = stringResource(R.string.password),
                aendern = aktionen::aendern,
            )
            zustand.meldung?.let {
                Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
            }
            Hauptknopf(
                onClick = aktionen::anlegen,
                enabled = !zustand.laeuft && zustand.imBrowser == null,
                modifier = Modifier.fillMaxWidth(),
            ) {
                if (zustand.laeuft) {
                    CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                } else {
                    Text(stringResource(R.string.check_and_create))
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SetupTopBar(back: (() -> Unit)?) {
    TopAppBar(
        title = { Text(stringResource(R.string.set_up_account)) },
        navigationIcon = {
            back?.let {
                IconButton(onClick = it) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.back))
                }
            }
        },
    )
}

internal val Provider.anzeigename: String
    get() =
        when (this) {
            Provider.GOOGLE -> "Google"
            Provider.MICROSOFT -> "Microsoft"
        }

/** Google und Microsoft: Anmeldung im Browser, ohne Server und Passwort. */
@Composable
private fun AnbieterKnoepfe(
    gesperrt: Boolean,
    gewaehlt: (Provider) -> Unit,
) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (anbieter in listOf(Provider.GOOGLE, Provider.MICROSOFT)) {
            OutlinedButton(
                onClick = { gewaehlt(anbieter) },
                enabled = !gesperrt,
                modifier = Modifier.weight(1f),
            ) {
                Text(stringResource(R.string.sign_in_with, anbieter.anzeigename))
            }
        }
    }
}

/** Solange die Anmeldeseite offen ist: was passiert, und der Weg zurück. */
@Composable
private fun ImBrowser(
    anbieter: Provider,
    aktionen: EinrichtenAktionen,
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
            Text(
                stringResource(R.string.signing_in_to_provider, anbieter.anzeigename),
                style = MaterialTheme.typography.bodyLarge,
            )
        }
        Text(
            stringResource(R.string.continues_after_consent),
            style = MaterialTheme.typography.bodyMedium,
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(onClick = aktionen::browserNochEinmal) { Text(stringResource(R.string.reopen_page)) }
            TextButton(onClick = aktionen::browserAbbrechen) { Text(stringResource(R.string.cancel)) }
        }
    }
}

/**
 * Öffnet die Anmeldeseite als Custom Tab — ohne androidx.browser: Das
 * Extra `SESSION` (auch leer) ist der ganze Vertrag, den Browser dafür
 * erwarten. Wer keine Custom Tabs kann, zeigt die Seite normal. Nie in
 * einer WebView: Google lehnt die ab, und niemand sähe, wem er sein Passwort
 * gibt. `false`, wenn es keinen Browser gibt.
 */
private fun anmeldeseiteOeffnen(
    kontext: Context,
    adresse: String,
): Boolean {
    val absicht =
        Intent(Intent.ACTION_VIEW, adresse.toUri())
            .putExtras(Bundle().apply { putBinder(CUSTOM_TAB_SITZUNG, null) })
    return try {
        kontext.startActivity(absicht)
        true
    } catch (_: ActivityNotFoundException) {
        false
    }
}

private const val CUSTOM_TAB_SITZUNG = "android.support.customtabs.extra.SESSION"

/** Die Felder eines Kontos — beim Einrichten und beim Bearbeiten dieselben. */
@Composable
internal fun Kontofelder(
    formular: Kontoformular,
    passwortBeschriftung: String,
    aendern: ((Kontoformular) -> Kontoformular) -> Unit,
) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        val protokolle =
            listOf(MailProtocol.IMAP to stringResource(R.string.imap_and_smtp), MailProtocol.JMAP to "JMAP")
        for ((protokoll, name) in protokolle) {
            FilterChip(
                selected = formular.protokoll == protokoll,
                onClick = { aendern { protokollWechseln(it, protokoll) } },
                label = { Text(name) },
            )
        }
    }
    Feld(stringResource(R.string.email_address), formular.adresse, art = Feldart.ADRESSE) { wert ->
        aendern { it.copy(adresse = wert) }
    }
    Feld(passwortBeschriftung, formular.passwort, art = Feldart.PASSWORT) { wert ->
        aendern { it.copy(passwort = wert) }
    }
    Feld(stringResource(R.string.sender_name_optional), formular.absendername) { wert ->
        aendern { it.copy(absendername = wert) }
    }
    Feld(stringResource(R.string.username_empty_address), formular.benutzer) { wert ->
        aendern { it.copy(benutzer = wert) }
    }
    val jmap = formular.protokoll == MailProtocol.JMAP
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        val server = stringResource(if (jmap) R.string.server_jmap else R.string.incoming_imap)
        Feld(server, formular.imapHost, Modifier.weight(2f), art = Feldart.SERVER) { wert ->
            aendern { it.copy(imapHost = wert) }
        }
        Feld(stringResource(R.string.port), formular.imapPort, Modifier.weight(1f), art = Feldart.ZAHL) { wert ->
            aendern { it.copy(imapPort = wert) }
        }
    }
    if (!jmap) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for ((starttls, name) in listOf(false to "TLS", true to "STARTTLS")) {
                FilterChip(
                    selected = formular.starttls == starttls,
                    onClick = { aendern { leseverschluesselungWaehlen(it, starttls) } },
                    label = { Text(name) },
                )
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            val ausgang = stringResource(R.string.outgoing_smtp)
            Feld(ausgang, formular.smtpHost, Modifier.weight(2f), art = Feldart.SERVER) { wert ->
                aendern { it.copy(smtpHost = wert) }
            }
            Feld(stringResource(R.string.port), formular.smtpPort, Modifier.weight(1f), art = Feldart.ZAHL) { wert ->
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
