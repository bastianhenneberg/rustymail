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
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.core.MessageInfo

/**
 * Über einer offenen Nachricht, gebaut wie die Leiste gesperrter Bilder: was
 * ausgeblendet ist und je ein Knopf, es zu zeigen.
 */
@Composable
internal fun Faltleiste(
    nachricht: MessageInfo,
    stapel: Stapel,
    umklappen: ((Stapel) -> Stapel) -> Unit,
) {
    val faltung = nachricht.quoteFold ?: return
    val verlaufOffen = nachricht.id in stapel.verlaufOffen
    val signaturOffen = nachricht.id in stapel.signaturOffen
    // Bei offenem Verlauf steht die Mail ganz da, samt Signatur.
    faltung.signatureLine?.takeIf { faltung.withoutSignature != null && !verlaufOffen }?.let { zeile ->
        Faltzeile(
            stringResource(R.string.signature_as_before, zeile),
            stringResource(if (signaturOffen) R.string.shorten_signature else R.string.whole_signature),
        ) {
            umklappen { it.signaturUmklappen(nachricht.id) }
        }
    }
    if (faltung.withoutQuote != null) {
        Faltzeile(
            verlaufstext(faltung.quotedCount.toInt(), verlaufOffen),
            stringResource(if (verlaufOffen) R.string.hide_history else R.string.show_history),
        ) { umklappen { it.verlaufUmklappen(nachricht.id) } }
    }
}

@Composable
private fun verlaufstext(
    zitierte: Int,
    offen: Boolean,
) = if (offen) {
    stringResource(R.string.history_shown)
} else {
    pluralStringResource(R.plurals.quoted_hidden, zitierte, zitierte)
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
