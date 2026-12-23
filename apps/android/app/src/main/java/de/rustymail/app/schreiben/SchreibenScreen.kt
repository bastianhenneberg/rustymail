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
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.lesen.Signaturblatt
import de.rustymail.app.schreiben.editor.Werkzeugleiste
import de.rustymail.app.ui.Meldungsleiste
import de.rustymail.app.ui.Texts
import de.rustymail.app.ui.langeZeit
import de.rustymail.app.ui.melden
import de.rustymail.app.ui.texts
import de.rustymail.core.ComposeKind
import de.rustymail.core.DraftContent
import de.rustymail.core.Signature

@Composable
fun SchreibenScreen(
    zustand: SchreibenZustand,
    aktionen: SchreibenAktionen,
    writing: WritingState = WritingState(),
) {
    val leiste = remember { SnackbarHostState() }
    zustand.meldung?.let { meldung ->
        LaunchedEffect(meldung) {
            leiste.melden(meldung)
            aktionen.meldungGezeigt()
        }
    }
    zustand.revision?.let { revision ->
        val applied = stringResource(R.string.revision_applied)
        val undo = stringResource(R.string.undo)
        LaunchedEffect(revision) {
            val answer = leiste.melden(applied, undo)
            if (answer == SnackbarResult.ActionPerformed) aktionen.undoRevision() else aktionen.revisionShown()
        }
    }
    val inhalt = zustand.inhalt
    Scaffold(
        topBar = {
            Kopfleiste(zustand, writing.available, aktionen)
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
                writing.available,
                Modifier.padding(innen).consumeWindowInsets(innen),
            )
        }
    }
    zustand.versandUnklarSeit?.let { VersandUnklar(it, aktionen) }
    if (zustand.nurTextFragen) NurTextFragen(aktionen)
    writing.panel?.let { WritingSheet(it, aktionen) }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Kopfleiste(
    zustand: SchreibenZustand,
    assistant: Boolean,
    aktionen: SchreibenAktionen,
) {
    val inhalt = zustand.inhalt
    val bereit = inhalt != null
    val laeuft = zustand.laeuft
    val formatiert = zustand.editor != null
    var menue by remember { mutableStateOf(false) }
    TopAppBar(
        title = {
            Text(
                titel(texts(), inhalt?.kind, zustand.fortgesetzt, inhalt?.subject),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        },
        navigationIcon = {
            IconButton(onClick = aktionen::schliessen) {
                Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.close_compose))
            }
        },
        actions = {
            AttachButton(enabled = bereit && !laeuft, aktionen::attach)
            IconButton(onClick = aktionen::verwerfen, enabled = bereit && !laeuft) {
                Icon(Icons.Filled.Delete, contentDescription = stringResource(R.string.discard))
            }
            Sendeknopf(frei = bereit && !laeuft, laeuft, aktionen::senden)
            IconButton(onClick = { menue = true }, enabled = bereit) {
                Icon(Icons.Filled.MoreVert, contentDescription = stringResource(R.string.more))
            }
            DropdownMenu(expanded = menue, onDismissRequest = { menue = false }) {
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.formatted)) },
                    leadingIcon = { RadioButton(selected = formatiert, onClick = null) },
                    onClick = {
                        menue = false
                        aktionen.schreibweiseWaehlen(true)
                    },
                )
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.plain_text)) },
                    leadingIcon = { RadioButton(selected = !formatiert, onClick = null) },
                    onClick = {
                        menue = false
                        aktionen.schreibweiseWaehlen(false)
                    },
                )
                // Also here: „Nur Text“ has no toolbar.
                if (assistant) {
                    HorizontalDivider()
                    WritingItems(aktionen) { menue = false }
                }
            }
        },
    )
}

@Composable
private fun Maske(
    zustand: SchreibenZustand,
    inhalt: DraftContent,
    aktionen: SchreibenAktionen,
    assistant: Boolean,
    modifier: Modifier,
) {
    val editor = zustand.editor
    Column(modifier.fillMaxSize().imePadding()) {
        Felder(zustand, inhalt, aktionen, Modifier.weight(1f))
        // Über der Tastatur, wie bei den Mail-Apps der Plattform.
        if (editor != null) {
            Werkzeugleiste(
                editor,
                aktionen::bildEinfuegen,
                assistant = if (assistant) ({ WritingButton(aktionen) }) else null,
            )
        }
    }
}

@Composable
private fun Felder(
    zustand: SchreibenZustand,
    inhalt: DraftContent,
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
            zustand.suggestedBy?.let { origin ->
                val gaps = editor?.gapNames ?: zustand.plainGaps.map { inhalt.text.substring(it) }
                SuggestionLabel(origin, gaps, aktionen::closeSuggestionLabel)
            }
        },
        nachricht = {
            if (editor != null) {
                Nachrichtenfeld(editor, aktionen::htmlEinfuegen)
            } else {
                OutlinedTextField(
                    value = inhalt.text,
                    onValueChange = { wert -> aktionen.aendern { it.copy(text = wert) } },
                    label = { Text(stringResource(R.string.message)) },
                    visualTransformation = GapMarks(zustand.plainGaps, MaterialTheme.colorScheme.tertiaryContainer),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        unten = { if (signatur != null) Signaturzeile(inhalt.withSignature, signatur, aktionen) },
    )
}

/** An, Kopie, Blindkopie und Betreff. */
@Composable
private fun Kopffelder(
    inhalt: DraftContent,
    aktionen: SchreibenAktionen,
) {
    var kopieZeigen by remember { mutableStateOf(false) }
    Column(Modifier.padding(bottom = 8.dp)) {
        Adressfeld(stringResource(R.string.to_field), inhalt.to) { wert -> aktionen.aendern { it.copy(to = wert) } }
        if (kopieZeigen || inhalt.cc.isNotEmpty() || inhalt.bcc.isNotEmpty()) {
            Adressfeld(stringResource(R.string.cc), inhalt.cc) { wert -> aktionen.aendern { it.copy(cc = wert) } }
            Adressfeld(stringResource(R.string.bcc), inhalt.bcc) { wert -> aktionen.aendern { it.copy(bcc = wert) } }
        } else {
            TextButton(onClick = { kopieZeigen = true }) { Text(stringResource(R.string.cc_and_bcc)) }
        }
        OutlinedTextField(
            value = inhalt.subject,
            onValueChange = { wert -> aktionen.aendern { it.copy(subject = wert) } },
            label = { Text(stringResource(R.string.subject)) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

/** Unter dem Text: die HTML-Signatur, wie sie mitgeht — nicht zum Bearbeiten, nur abzuschalten. */
@Composable
private fun Signaturzeile(
    an: Boolean,
    signatur: Signature,
    aktionen: SchreibenAktionen,
) {
    Row(Modifier.fillMaxWidth().padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(
            stringResource(R.string.attach_signature),
            Modifier.weight(1f),
            style = MaterialTheme.typography.bodyMedium,
        )
        Switch(checked = an, onCheckedChange = { wert -> aktionen.aendern { it.copy(withSignature = wert) } })
    }
    if (an) Signaturblatt(signatur, Modifier.padding(top = 4.dp))
}

/** Nach „Nur Text“ bleibt nur Text: Formatierung, Listen und Bilder gehen. */
@Composable
private fun NurTextFragen(aktionen: SchreibenAktionen) {
    AlertDialog(
        onDismissRequest = { aktionen.nurTextAntworten(false) },
        title = { Text(stringResource(R.string.write_plain_question)) },
        text = {
            Text(
                stringResource(R.string.plain_text_loses_formatting),
                style = MaterialTheme.typography.bodyMedium,
            )
        },
        confirmButton = {
            TextButton(onClick = { aktionen.nurTextAntworten(true) }) { Text(stringResource(R.string.plain_text)) }
        },
        dismissButton = {
            TextButton(onClick = { aktionen.nurTextAntworten(false) }) { Text(stringResource(R.string.cancel)) }
        },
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
        title = { Text(stringResource(R.string.did_the_mail_go_out)) },
        text = {
            Text(
                stringResource(R.string.sending_broke_off_at, langeZeit(texts(), seit)),
                style = MaterialTheme.typography.bodyMedium,
            )
        },
        confirmButton = {
            TextButton(onClick = { aktionen.versandKlaeren(gesendet = false) }) {
                Text(stringResource(R.string.send_anyway))
            }
        },
        dismissButton = {
            TextButton(onClick = { aktionen.versandKlaeren(gesendet = true) }) {
                Text(stringResource(R.string.treat_as_sent))
            }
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
    texts: Texts,
    art: ComposeKind?,
    fortgesetzt: Boolean,
    betreff: String?,
): String =
    when {
        fortgesetzt -> betreff?.trim().orEmpty().ifEmpty { texts.get(R.string.draft) }
        else -> texts.get(titel(art))
    }

private fun titel(art: ComposeKind?): Int =
    when (art) {
        ComposeKind.REPLY, ComposeKind.REPLY_ALL -> R.string.reply
        ComposeKind.FORWARD -> R.string.forward
        else -> R.string.new_message
    }
