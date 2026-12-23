package de.rustymail.app.lesen

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import de.rustymail.core.Signature

/**
 * Die HTML-Signatur, wie sie beim Empfänger aussieht: in derselben
 * abgeschotteten WebView wie die Originalansicht, immer hell (so sehen sie
 * fast alle Empfänger) und ohne Netz — ihre Bilder liegen in [signatur].
 */
@Composable
fun Signaturblatt(
    signatur: Signature,
    modifier: Modifier = Modifier,
) {
    val html = signatur.html ?: return
    val dokument =
        remember(html) {
            Abschottung.dokument(
                // Wie im Versand: Bilder nie breiter als das Blatt.
                "<!DOCTYPE html><html><head><style>img{max-width:100%;height:auto}</style></head>" +
                    "<body style=\"margin:8px;background:#fff\">$html</body></html>",
                fremdeErlaubt = false,
            )
        }
    // Die WebView behält die Wand, die sie beim ersten Zeichnen bekam, und
    // damit deren Lambda: Es muss die Bilder von jetzt lesen, nicht die von
    // damals — sonst fehlt ein eben eingefügtes Logo.
    val bilder by rememberUpdatedState(signatur.images)
    Mailblatt(
        dokument,
        dunkel = false,
        anfrage = { adresse -> signaturAnfrage(adresse, bilder) },
        modifier = modifier.fillMaxWidth().height(HOEHE.dp),
    ) { _ -> }
}

/** Nur die eigenen Bilder der Signatur; alles andere lehnt die Wand ab. */
internal fun signaturAnfrage(
    adresse: String,
    bilder: List<de.rustymail.core.SignatureImage>,
): Abschottung.Antwort =
    Abschottung.antworten(
        adresse,
        fremdeErlaubt = false,
        inline = { kennung ->
            bilder.firstOrNull { it.contentId == kennung }?.let { Abschottung.Bild(it.mediaType, it.content) }
        },
        fremd = { null },
    )

private const val HOEHE = 220
