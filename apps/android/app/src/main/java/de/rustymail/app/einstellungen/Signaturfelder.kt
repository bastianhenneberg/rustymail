package de.rustymail.app.einstellungen

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import de.rustymail.app.lesen.Signaturblatt
import de.rustymail.kern.Datei
import de.rustymail.kern.Signaturart

/**
 * Die Signatur eines Kontos: Text wie bisher, oder HTML aus Outlook, einem
 * Generator oder vom Webdesigner — eingefügt oder aus einer Datei, mit
 * eingebetteten Bildern und einer Vorschau, wie der Empfänger sie sieht.
 * Kein Editor: Gestaltet wird anderswo.
 */
@Composable
internal fun Signaturfelder(
    zustand: KontoZustand,
    aktionen: KontoAktionen,
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Signatur", style = MaterialTheme.typography.titleMedium)
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
            listOf(Signaturart.TEXT to "Text", Signaturart.HTML to "HTML mit Bildern").forEachIndexed {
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
        if (zustand.signaturart == Signaturart.TEXT) {
            OutlinedTextField(
                value = zustand.signatur,
                onValueChange = aktionen::signaturAendern,
                label = { Text("Unter jeder neuen Mail (leer: keine)") },
                modifier = Modifier.fillMaxWidth().heightIn(min = 120.dp),
            )
        } else {
            HtmlSignatur(zustand, aktionen)
        }
    }
}

@Composable
private fun HtmlSignatur(
    zustand: KontoZustand,
    aktionen: KontoAktionen,
) {
    Text(
        "HTML einfügen oder aus einer Datei laden. Skripte, Formulare und fremdes CSS entfernt " +
            "RustyMail beim Übernehmen.",
        style = MaterialTheme.typography.bodySmall,
    )
    OutlinedTextField(
        value = zustand.html,
        onValueChange = aktionen::htmlAendern,
        label = { Text("HTML der Signatur") },
        textStyle = MaterialTheme.typography.bodySmall,
        modifier = Modifier.fillMaxWidth().heightIn(min = 120.dp, max = 220.dp),
    )
    val fremde = zustand.htmlSignatur?.fremdeBilder ?: 0u
    Knoepfe(frei = !zustand.signaturLaeuft, fremde = fremde, aktionen)
    if (fremde > 0u) {
        Text(
            "Diese Signatur lädt Bilder von einem fremden Server. Viele Empfänger blockieren das — " +
                "„Bilder übernehmen“ holt sie einmal und bettet sie ein.",
            style = MaterialTheme.typography.bodySmall,
        )
    }
    zustand.hinweise.forEach { Text(it, style = MaterialTheme.typography.bodySmall) }
    zustand.htmlSignatur?.let {
        Text("So sieht sie beim Empfänger aus:", style = MaterialTheme.typography.bodySmall)
        Signaturblatt(it)
    }
}

@Composable
private fun Knoepfe(
    frei: Boolean,
    fremde: UInt,
    aktionen: KontoAktionen,
) {
    val kontext = LocalContext.current
    val htmlWahl =
        rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
            uri?.let { lesen(kontext, it) }?.let {
                aktionen.htmlAendern(it.inhalt.decodeToString())
                aktionen.htmlUebernehmen()
            }
        }
    val bildWahl =
        rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
            uri?.let { lesen(kontext, it) }?.let(aktionen::bildEinfuegen)
        }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton(onClick = aktionen::htmlUebernehmen, enabled = frei) { Text("Übernehmen") }
        OutlinedButton(onClick = { htmlWahl.launch("text/html") }, enabled = frei) { Text("Aus Datei") }
        OutlinedButton(onClick = { bildWahl.launch("image/*") }, enabled = frei) { Text("Bild einfügen") }
        if (fremde > 0u) {
            OutlinedButton(onClick = aktionen::bilderUebernehmen, enabled = frei) {
                Text("Bilder übernehmen ($fremde)")
            }
        }
    }
}

/** Grösser liest niemand ein: Der Kern lehnt über 1 MB ohnehin ab, mit Begründung. */
private const val LESEGRENZE = 8 * 1024 * 1024

/** Eine gewählte Datei: Name, Typ, Inhalt — oder `null`, wenn sie nicht lesbar ist. */
private fun lesen(
    kontext: Context,
    uri: Uri,
): Datei? {
    val aufloeser = kontext.contentResolver
    val name =
        aufloeser.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { zeiger ->
            if (zeiger.moveToFirst()) zeiger.getString(0) else null
        } ?: "datei"
    val inhalt =
        aufloeser.openInputStream(uri)?.use { strom ->
            val puffer = java.io.ByteArrayOutputStream()
            val stueck = ByteArray(STUECK)
            while (puffer.size() <= LESEGRENZE) {
                val gelesen = strom.read(stueck)
                if (gelesen < 0) break
                puffer.write(stueck, 0, gelesen)
            }
            // Was darüber ist, bleibt ungelesen: Zu gross ist es so oder so, und
            // das sagt der Kern mit der Grenze dazu.
            puffer.toByteArray()
        } ?: return null
    return Datei(dateiname = name, medientyp = aufloeser.getType(uri), inhalt = inhalt)
}

private const val STUECK = 64 * 1024
