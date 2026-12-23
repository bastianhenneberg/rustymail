package de.rustymail.app.einstellungen

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import de.rustymail.app.lesen.Signaturblatt
import de.rustymail.app.schreiben.editor.Editorflaeche
import de.rustymail.app.schreiben.editor.Schreibeditor
import de.rustymail.app.schreiben.editor.Werkzeugleiste
import de.rustymail.app.ui.dateiLesen
import de.rustymail.core.SignatureKind

/**
 * Die Signatur eines Kontos: Text wie bisher, oder formatiert im selben
 * Editor wie eine Mail (#11455) — mit Bildern, Links und Tabellen, die aus
 * einer importierten Signatur stammen und erhalten bleiben. HTML aus
 * Outlook oder vom Webdesigner kommt über „HTML einfügen“ oder „Aus Datei
 * laden“ herein, bereinigt vom Kern.
 */
@Composable
internal fun Signaturfelder(
    zustand: KontoZustand,
    aktionen: KontoAktionen,
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text("Formatiert schreiben", style = MaterialTheme.typography.bodyLarge)
                Text(
                    "Neue Mails beginnen mit Fett, Listen, Links und Bildern — sonst als reiner Text.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Switch(checked = zustand.formatiert, onCheckedChange = aktionen::formatiertWaehlen)
        }
        Text("Signatur", style = MaterialTheme.typography.titleMedium)
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
            listOf(SignatureKind.TEXT to "Text", SignatureKind.HTML to "Formatiert").forEachIndexed {
                stelle,
                (art, name),
                ->
                SegmentedButton(
                    selected = zustand.signaturart == art,
                    onClick = { aktionen.signaturartWaehlen(art) },
                    shape = SegmentedButtonDefaults.itemShape(stelle, 2),
                ) { Text(name) }
            }
        }
        val editor = zustand.editor
        if (zustand.signaturart == SignatureKind.TEXT) {
            OutlinedTextField(
                value = zustand.signatur,
                onValueChange = aktionen::signaturAendern,
                label = { Text("Unter jeder neuen Mail (leer: keine)") },
                modifier = Modifier.fillMaxWidth().heightIn(min = 120.dp),
            )
        } else if (editor != null) {
            FormatierteSignatur(zustand, editor, aktionen)
        }
    }
}

@Composable
private fun FormatierteSignatur(
    zustand: KontoZustand,
    editor: Schreibeditor,
    aktionen: KontoAktionen,
) {
    Column(Modifier.fillMaxWidth().border(1.dp, MaterialTheme.colorScheme.outline, MaterialTheme.shapes.small)) {
        Werkzeugleiste(editor, aktionen::bildEinfuegen)
        Editorflaeche(
            editor,
            beiHtml = aktionen::htmlImportieren,
            modifier = Modifier.padding(horizontal = 12.dp).heightIn(min = 120.dp),
            beschriftung = "Signatur",
        )
    }
    val fremde = zustand.htmlSignatur?.remoteImages ?: 0u
    Importknoepfe(frei = !zustand.signaturLaeuft, fremde = fremde, aktionen)
    if (fremde > 0u) {
        Text(
            "Die gespeicherte Signatur lädt $fremde Bild(er) von einem fremden Server. Viele Empfänger " +
                "blockieren das, und der Editor zeigt sie nicht — „Bilder übernehmen“ holt sie einmal und " +
                "bettet sie ein.",
            style = MaterialTheme.typography.bodySmall,
        )
    }
    zustand.hinweise.forEach { Text(it, style = MaterialTheme.typography.bodySmall) }
    zustand.htmlSignatur?.let {
        Text("Zuletzt gespeichert, wie der Empfänger sie sieht:", style = MaterialTheme.typography.bodySmall)
        Signaturblatt(it)
    }
}

@Composable
private fun Importknoepfe(
    frei: Boolean,
    fremde: UInt,
    aktionen: KontoAktionen,
) {
    val kontext = LocalContext.current
    var einfuegenZeigen by remember { mutableStateOf(false) }
    val htmlWahl =
        rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
            uri?.let { dateiLesen(kontext, it) }?.let { aktionen.htmlImportieren(it.content.decodeToString()) }
        }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton(onClick = { einfuegenZeigen = true }, enabled = frei) { Text("HTML einfügen") }
        OutlinedButton(onClick = { htmlWahl.launch("text/html") }, enabled = frei) { Text("Aus Datei laden") }
        if (fremde > 0u) {
            OutlinedButton(onClick = aktionen::bilderUebernehmen, enabled = frei) {
                Text("Bilder übernehmen ($fremde)")
            }
        }
    }
    if (einfuegenZeigen) {
        HtmlEinfuegen(
            uebernehmen = {
                einfuegenZeigen = false
                aktionen.htmlImportieren(it)
            },
            abbrechen = { einfuegenZeigen = false },
        )
    }
}

/** Den Quelltext einer Signatur (aus Outlook, einem Generator) einfügen. Er ersetzt den Inhalt des Editors. */
@Composable
private fun HtmlEinfuegen(
    uebernehmen: (String) -> Unit,
    abbrechen: () -> Unit,
) {
    var html by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = abbrechen,
        title = { Text("HTML einfügen") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    "Der Quelltext ersetzt die Signatur im Editor. Skripte, Formulare und fremdes CSS entfernt " +
                        "RustyMail; Tabellen bleiben, wie sie sind.",
                    style = MaterialTheme.typography.bodySmall,
                )
                OutlinedTextField(
                    value = html,
                    onValueChange = { html = it },
                    label = { Text("HTML der Signatur") },
                    textStyle = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 120.dp, max = 240.dp),
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { uebernehmen(html) }, enabled = html.isNotBlank()) { Text("Übernehmen") }
        },
        dismissButton = { TextButton(onClick = abbrechen) { Text("Abbrechen") } },
    )
}
