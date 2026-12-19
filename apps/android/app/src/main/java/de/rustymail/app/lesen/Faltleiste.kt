package de.rustymail.app.lesen

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.rustymail.kern.NachrichtAnsicht

/**
 * Über einer offenen Nachricht, gebaut wie die Leiste gesperrter Bilder: was
 * ausgeblendet ist und je ein Knopf, es zu zeigen.
 */
@Composable
internal fun Faltleiste(
    nachricht: NachrichtAnsicht,
    stapel: Stapel,
    umklappen: ((Stapel) -> Stapel) -> Unit,
) {
    val faltung = nachricht.faltung ?: return
    val verlaufOffen = nachricht.id in stapel.verlaufOffen
    val signaturOffen = nachricht.id in stapel.signaturOffen
    // Bei offenem Verlauf steht die Mail ganz da, samt Signatur.
    faltung.signaturZeile?.takeIf { faltung.ohneSignatur != null && !verlaufOffen }?.let { zeile ->
        Faltzeile("Signatur wie zuvor: $zeile", if (signaturOffen) "Signatur kürzen" else "Ganze Signatur") {
            umklappen { it.signaturUmklappen(nachricht.id) }
        }
    }
    if (faltung.ohneVerlauf != null) {
        Faltzeile(
            verlaufstext(faltung.zitierte.toInt(), verlaufOffen),
            if (verlaufOffen) "Verlauf ausblenden" else "Verlauf zeigen",
        ) { umklappen { it.verlaufUmklappen(nachricht.id) } }
    }
}

private fun verlaufstext(
    zitierte: Int,
    offen: Boolean,
) = when {
    offen -> "Verlauf eingeblendet"
    zitierte == 1 -> "1 zitierte Nachricht ausgeblendet, sie steht im Gespräch"
    else -> "$zitierte zitierte Nachrichten ausgeblendet, alle stehen im Gespräch"
}

@Composable
private fun Faltzeile(
    text: String,
    knopf: String,
    umklappen: () -> Unit,
) {
    Surface(color = MaterialTheme.colorScheme.secondaryContainer, modifier = Modifier.fillMaxWidth()) {
        Row(Modifier.padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                text,
                style = MaterialTheme.typography.bodySmall,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            TextButton(onClick = umklappen) { Text(knopf) }
        }
    }
}
