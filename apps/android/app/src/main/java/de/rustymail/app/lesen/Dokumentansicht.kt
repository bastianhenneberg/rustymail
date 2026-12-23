package de.rustymail.app.lesen

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.ui.LocalMailFont
import de.rustymail.app.ui.forMail
import de.rustymail.app.ui.zusatzfarben
import de.rustymail.core.Block
import de.rustymail.core.Body
import de.rustymail.core.TextSection

/**
 * Der Textkörper einer Nachricht, schlicht: das flache Dokument des Kerns,
 * mit Compose gezeichnet. Keine WebView, kein Netz — fremde Bilder stehen
 * als Platzhalter da. HTML zeigt die Leseansicht sonst im [Originalblatt].
 *
 * [verweis] bekommt jede angetippte Adresse; die Oberfläche fragt, bevor sie
 * etwas öffnet.
 */
@Composable
fun Koerperansicht(
    koerper: Body,
    verweis: (String) -> Unit,
) {
    // The plain view names no font: the family chosen for such mails.
    MaterialTheme(typography = MaterialTheme.typography.forMail(LocalMailFont.current)) { Koerper(koerper, verweis) }
}

@Composable
private fun Koerper(
    koerper: Body,
    verweis: (String) -> Unit,
) {
    SelectionContainer {
        when (koerper) {
            is Body.Text -> {
                Text(koerper.content, style = MaterialTheme.typography.bodyLarge)
            }

            is Body.Html -> {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    koerper.document.blocks.forEach { Blockansicht(it, verweis) }
                }
            }
        }
    }
}

@Composable
private fun Blockansicht(
    block: Block,
    verweis: (String) -> Unit,
) {
    when (block) {
        is Block.Paragraph -> {
            Zitiert(block.quoteLevel.toInt()) {
                Text(text(block.sections, verweis), style = MaterialTheme.typography.bodyLarge)
            }
        }

        is Block.Heading -> {
            Text(
                text(block.sections, verweis),
                style = with(MaterialTheme.typography) { if (block.level <= 2u) titleLarge else titleMedium },
            )
        }

        is Block.ListItem -> {
            Row(Modifier.padding(start = (EINZUG * block.depth.toInt()).dp)) {
                Text(block.number?.let { "$it." } ?: "•", modifier = Modifier.width(24.dp))
                Text(text(block.sections, verweis), style = MaterialTheme.typography.bodyLarge)
            }
        }

        is Block.Divider -> {
            HorizontalDivider()
        }

        is Block.ComposeImage -> {
            Surface(color = MaterialTheme.colorScheme.surfaceVariant, shape = MaterialTheme.shapes.small) {
                Text(
                    if (block.old.isNotBlank()) {
                        stringResource(R.string.image_with_name, block.old)
                    } else {
                        stringResource(R.string.image)
                    },
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                )
            }
        }

        is Block.TableRow -> {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                block.cells.forEach { zelle ->
                    Text(
                        zelle,
                        fontWeight = if (block.headerLine) FontWeight.Bold else FontWeight.Normal,
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        }
    }
}

/** Zitiertes mit einem Strich je Ebene am Rand, wie in Mailprogrammen üblich. */
@Composable
private fun Zitiert(
    ebene: Int,
    inhalt: @Composable () -> Unit,
) {
    if (ebene == 0) {
        inhalt()
        return
    }
    Row(Modifier.height(IntrinsicSize.Min)) {
        repeat(ebene) {
            Box(
                Modifier
                    .padding(end = 8.dp)
                    .width(3.dp)
                    .fillMaxHeight()
                    .background(MaterialTheme.colorScheme.outlineVariant),
            )
        }
        Box(Modifier.weight(1f)) { inhalt() }
    }
}

@Composable
private fun text(
    abschnitte: List<TextSection>,
    verweis: (String) -> Unit,
): AnnotatedString {
    val linkfarbe = zusatzfarben.verweis
    return buildAnnotatedString {
        abschnitte.forEach { abschnitt ->
            val stil =
                SpanStyle(
                    fontWeight = if (abschnitt.bold) FontWeight.Bold else null,
                    fontStyle = if (abschnitt.italic) FontStyle.Italic else null,
                )
            val ziel = abschnitt.link
            if (ziel == null) {
                withStyle(stil) { append(abschnitt.text) }
            } else {
                withLink(
                    LinkAnnotation.Clickable(
                        tag = ziel,
                        styles = TextLinkStyles(SpanStyle(linkfarbe, textDecoration = TextDecoration.Underline)),
                        linkInteractionListener = { verweis(ziel) },
                    ),
                ) { withStyle(stil) { append(abschnitt.text) } }
            }
        }
    }
}

private const val EINZUG = 16
