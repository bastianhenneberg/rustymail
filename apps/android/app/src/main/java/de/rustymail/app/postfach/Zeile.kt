package de.rustymail.app.postfach

import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.rustymail.app.ui.Absenderkreis
import de.rustymail.app.ui.Symbole
import de.rustymail.app.ui.kurzeZeit
import de.rustymail.app.ui.wannLesbar
import de.rustymail.app.ui.zusatzfarben
import de.rustymail.kern.ThreadZeile
import java.time.Instant
import java.time.ZonedDateTime

/** Eine Gesprächszeile. Ungelesenes fett und mit Punkt. */
@Composable
internal fun Zeile(
    zeile: ThreadZeile,
    entwurf: Boolean,
    gewaehlt: Boolean = false,
    lang: () -> Unit = {},
    oeffnen: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .background(
                if (gewaehlt) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.surface,
            ).combinedClickable(onClick = oeffnen, onLongClick = lang, onLongClickLabel = "Auswählen")
            .semantics { if (gewaehlt) contentDescription = "ausgewählt" }
            .padding(start = 6.dp, end = 16.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.Top,
    ) {
        // Mittig neben dem Kreis, der 40 dp hoch ist.
        Box(Modifier.padding(top = 16.dp).size(8.dp)) {
            if (zeile.ungelesen) {
                Box(Modifier.size(8.dp).background(zusatzfarben.ungelesen, CircleShape))
            }
        }
        Spacer(Modifier.width(6.dp))
        Absenderkreis(zeile.absenderbild, gewaehlt)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Kopf(zeile, entwurf)
            Betreff(zeile)
            zeile.schlummertBis?.let { Weckzeit(it) }
            if (zeile.vorschau.isNotBlank()) {
                Text(
                    zeile.vorschau,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/** Wer, wie viele Nachrichten, wann. */
@Composable
private fun Kopf(
    zeile: ThreadZeile,
    entwurf: Boolean,
) {
    val gewicht = if (zeile.ungelesen) FontWeight.Bold else FontWeight.Normal
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            text = beteiligte(zeile, entwurf),
            fontWeight = gewicht,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (zeile.anzahl > 1u) CountBadge(zeile.anzahl)
        Spacer(Modifier.width(8.dp))
        Text(
            kurzeZeit(zeile.letzteNachrichtAm),
            style = MaterialTheme.typography.labelMedium,
            fontWeight = gewicht,
            color = with(MaterialTheme.colorScheme) { if (zeile.ungelesen) primary else onSurfaceVariant },
        )
    }
}

/** Betreff, Anhang, Stern. */
@Composable
private fun Betreff(zeile: ThreadZeile) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            zeile.betreff,
            fontWeight = if (zeile.ungelesen) FontWeight.Bold else FontWeight.Normal,
            style = MaterialTheme.typography.bodyMedium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (zeile.hatAnhang) {
            Icon(
                Symbole.Anhang,
                contentDescription = "Mit Anhang",
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(16.dp),
            )
        }
        if (zeile.markiert) {
            Icon(
                Icons.Filled.Star,
                contentDescription = "Markiert",
                tint = zusatzfarben.stern,
                modifier = Modifier.size(16.dp),
            )
        }
    }
}

private fun beteiligte(
    zeile: ThreadZeile,
    entwurf: Boolean,
): String {
    val namen = zeile.beteiligte.joinToString(", ")
    return when {
        // Der Kern nennt Entwürfe schon „An: …", wie auf dem Desktop.
        entwurf -> namen.ifEmpty { "Entwurf" }

        namen.isEmpty() -> "(unbekannt)"

        else -> namen
    }
}

/** In der Zeile eines geschlummerten Gesprächs: wann es wieder auftaucht. */
@Composable
private fun Weckzeit(bis: Long) {
    val jetzt = ZonedDateTime.now()
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        Icon(
            Symbole.Wecker,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.tertiary,
            modifier = Modifier.size(14.dp),
        )
        Text(
            "bis ${wannLesbar(Instant.ofEpochMilli(bis).atZone(jetzt.zone), jetzt)}",
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.tertiary,
        )
    }
}

/**
 * How many messages a conversation has, right behind the names (#11776, as the
 * desktop's #11760): a small box on the secondary container, so it reads as a
 * count at a glance and not as part of a name. The core includes one's own
 * replies from „Gesendet“, as many as the conversation shows.
 */
@Composable
private fun CountBadge(count: UInt) {
    Surface(
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
        shape = MaterialTheme.shapes.extraSmall,
        modifier =
            Modifier
                .padding(start = 6.dp)
                .semantics { contentDescription = "$count Nachrichten" },
    ) {
        Text(
            count.toString(),
            style = MaterialTheme.typography.labelMedium,
            fontWeight = FontWeight.SemiBold,
            textAlign = TextAlign.Center,
            modifier = Modifier.widthIn(min = BADGE_MIN).padding(horizontal = 5.dp),
        )
    }
}

private val BADGE_MIN = 18.dp
