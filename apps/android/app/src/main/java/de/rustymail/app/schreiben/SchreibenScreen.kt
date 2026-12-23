package de.rustymail.app.schreiben

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.rustymail.app.lesen.Signaturblatt
import de.rustymail.app.schreiben.editor.Werkzeugleiste
import de.rustymail.app.ui.Meldungsleiste
import de.rustymail.app.ui.langeZeit
import de.rustymail.app.ui.melden
import de.rustymail.kern.Entwurfsinhalt
import de.rustymail.kern.Schreibart
import de.rustymail.kern.Signatur

@Composable
fun SchreibenScreen(
    zustand: SchreibenZustand,
    aktionen: SchreibenAktionen,
) {
    val leiste = remember { SnackbarHostState() }
    zustand.meldung?.let { meldung ->
        LaunchedEffect(meldung) {
            leiste.melden(meldung)
            aktionen.meldungGezeigt()
        }
    }
    val inhalt = zustand.inhalt
    Scaffold(
        topBar = {
            Kopfleiste(
                titel(inhalt?.art, zustand.fortgesetzt, inhalt?.betreff),
                bereit = inhalt != null,
                laeuft = zustand.laeuft,
                formatiert = zustand.editor != null,
                aktionen,
            )
        },
        snackbarHost = {
            // Über der Tastatur, sonst läge die Meldung unsichtbar dahinter. Die
            // Navigationsleiste hat der Scaffold schon abgezogen.
            Meldungsleiste(leiste, Modifier.consumeWindowInsets(WindowInsets.navigationBars).imePadding())
        },
    ) { innen ->
        if (inhalt == null) {
            LinearProgressIndicator(Modifier.padding(innen).fillMaxWidth())
        } else {
            // Was der Scaffold unten schon abzieht (die Navigationsleiste), steckt
            // auch im Abstand der Tastatur: verbraucht, sonst klafft eine Lücke.
            Maske(
                zustand,
                inhalt,
                aktionen,
                Modifier.padding(innen).consumeWindowInsets(innen),
            )
        }
    }
    zustand.versandUnklarSeit?.let { VersandUnklar(it, aktionen) }
    if (zustand.nurTextFragen) NurTextFragen(aktionen)
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Kopfleiste(
    titel: String,
    bereit: Boolean,
    laeuft: Boolean,
    formatiert: Boolean,
    aktionen: SchreibenAktionen,
) {
    var menue by remember { mutableStateOf(false) }
    TopAppBar(
        title = { Text(titel, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        navigationIcon = {
            IconButton(onClick = aktionen::schliessen) {
                Icon(Icons.Filled.Close, contentDescription = "Schliessen")
            }
        },
        actions = {
            AttachButton(enabled = bereit && !laeuft, aktionen::attach)
            IconButton(onClick = aktionen::verwerfen, enabled = bereit && !laeuft) {
                Icon(Icons.Filled.Delete, contentDescription = "Verwerfen")
            }
            Sendeknopf(frei = bereit && !laeuft, laeuft, aktionen::senden)
            IconButton(onClick = { menue = true }, enabled = bereit) {
                Icon(Icons.Filled.MoreVert, contentDescription = "Mehr")
            }
            DropdownMenu(expanded = menue, onDismissRequest = { menue = false }) {
                DropdownMenuItem(
                    text = { Text("Formatiert") },
                    leadingIcon = { RadioButton(selected = formatiert, onClick = null) },
                    onClick = {
                        menue = false
                        aktionen.schreibweiseWaehlen(true)
                    },
                )
                DropdownMenuItem(
                    text = { Text("Nur Text") },
                    leadingIcon = { RadioButton(selected = !formatiert, onClick = null) },
                    onClick = {
                        menue = false
                        aktionen.schreibweiseWaehlen(false)
                    },
                )
            }
        },
    )
}

@Composable
private fun Maske(
    zustand: SchreibenZustand,
    inhalt: Entwurfsinhalt,
    aktionen: SchreibenAktionen,
    modifier: Modifier,
) {
    val editor = zustand.editor
    Column(modifier.fillMaxSize().imePadding()) {
        Felder(zustand, inhalt, aktionen, Modifier.weight(1f))
        // Über der Tastatur, wie bei den Mail-Apps der Plattform.
        if (editor != null) Werkzeugleiste(editor, aktionen::bildEinfuegen)
    }
}

@Composable
private fun Felder(
    zustand: SchreibenZustand,
    inhalt: Entwurfsinhalt,
    aktionen: SchreibenAktionen,
    modifier: Modifier,
) {
    val editor = zustand.editor
    val signatur = zustand.signatur
    Nachrichtfuellend(
        modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 8.dp),
        oben = {
            Kopffelder(inhalt, aktionen)
            if (zustand.attachments.isNotEmpty()) AttachmentChips(zustand.attachments, aktionen::removeAttachment)
        },
        nachricht = {
            if (editor != null) {
                Nachrichtenfeld(editor, aktionen::htmlEinfuegen)
            } else {
                OutlinedTextField(
                    value = inhalt.text,
                    onValueChange = { wert -> aktionen.aendern { it.copy(text = wert) } },
                    label = { Text("Nachricht") },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        unten = { if (signatur != null) Signaturzeile(inhalt.mitSignatur, signatur, aktionen) },
    )
}

/** An, Kopie, Blindkopie und Betreff. */
@Composable
private fun Kopffelder(
    inhalt: Entwurfsinhalt,
    aktionen: SchreibenAktionen,
) {
    var kopieZeigen by remember { mutableStateOf(false) }
    Column(Modifier.padding(bottom = 8.dp)) {
        Adressfeld("An", inhalt.an) { wert -> aktionen.aendern { it.copy(an = wert) } }
        if (kopieZeigen || inhalt.kopie.isNotEmpty() || inhalt.blindkopie.isNotEmpty()) {
            Adressfeld("Kopie", inhalt.kopie) { wert -> aktionen.aendern { it.copy(kopie = wert) } }
            Adressfeld("Blindkopie", inhalt.blindkopie) { wert -> aktionen.aendern { it.copy(blindkopie = wert) } }
        } else {
            TextButton(onClick = { kopieZeigen = true }) { Text("Kopie, Blindkopie") }
        }
        OutlinedTextField(
            value = inhalt.betreff,
            onValueChange = { wert -> aktionen.aendern { it.copy(betreff = wert) } },
            label = { Text("Betreff") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

/** Unter dem Text: die HTML-Signatur, wie sie mitgeht — nicht zum Bearbeiten, nur abzuschalten. */
@Composable
private fun Signaturzeile(
    an: Boolean,
    signatur: Signatur,
    aktionen: SchreibenAktionen,
) {
    Row(Modifier.fillMaxWidth().padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Text("Signatur anhängen", Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
        Switch(checked = an, onCheckedChange = { wert -> aktionen.aendern { it.copy(mitSignatur = wert) } })
    }
    if (an) Signaturblatt(signatur, Modifier.padding(top = 4.dp))
}

/** Nach „Nur Text“ bleibt nur Text: Formatierung, Listen und Bilder gehen. */
@Composable
private fun NurTextFragen(aktionen: SchreibenAktionen) {
    AlertDialog(
        onDismissRequest = { aktionen.nurTextAntworten(false) },
        title = { Text("Als reinen Text schreiben?") },
        text = {
            Text(
                "Fett, Listen, Links und Bilder dieser Mail gehen dabei verloren. Der Text bleibt.",
                style = MaterialTheme.typography.bodyMedium,
            )
        },
        confirmButton = { TextButton(onClick = { aktionen.nurTextAntworten(true) }) { Text("Nur Text") } },
        dismissButton = { TextButton(onClick = { aktionen.nurTextAntworten(false) }) { Text("Abbrechen") } },
    )
}

/** Der Kern weiss nicht, ob der letzte Versuch durchging: Der Mensch entscheidet. */
@Composable
private fun VersandUnklar(
    seit: Long,
    aktionen: SchreibenAktionen,
) {
    AlertDialog(
        onDismissRequest = {},
        title = { Text("Ging die Mail raus?") },
        text = {
            Text(
                "Beim Versuch am ${langeZeit(seit)} brach das Senden ab, und in „Gesendet“ liegt die Mail " +
                    "nicht. Ob sie angekommen ist, weiss niemand.",
                style = MaterialTheme.typography.bodyMedium,
            )
        },
        confirmButton = {
            TextButton(onClick = { aktionen.versandKlaeren(gesendet = false) }) { Text("Trotzdem senden") }
        },
        dismissButton = {
            TextButton(onClick = { aktionen.versandKlaeren(gesendet = true) }) { Text("Als gesendet behandeln") }
        },
    )
}

@Composable
private fun Adressfeld(
    beschriftung: String,
    wert: String,
    neu: (String) -> Unit,
) {
    OutlinedTextField(
        value = wert,
        onValueChange = neu,
        label = { Text(beschriftung) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Email, autoCorrectEnabled = false),
        modifier = Modifier.fillMaxWidth(),
    )
}

/**
 * Ein fortgesetzter Entwurf heisst nach seinem Betreff — „Neue Nachricht"
 * wäre er nicht, und „Antworten" sagt nicht, welcher von mehreren es ist.
 */
internal fun titel(
    art: Schreibart?,
    fortgesetzt: Boolean,
    betreff: String?,
): String =
    when {
        fortgesetzt -> betreff?.trim().orEmpty().ifEmpty { "Entwurf" }
        else -> titel(art)
    }

private fun titel(art: Schreibart?): String =
    when (art) {
        Schreibart.ANTWORTEN, Schreibart.ALLEN_ANTWORTEN -> "Antworten"
        Schreibart.WEITERLEITEN -> "Weiterleiten"
        else -> "Neue Nachricht"
    }
