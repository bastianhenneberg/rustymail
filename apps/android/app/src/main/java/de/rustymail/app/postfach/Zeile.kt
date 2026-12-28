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
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.ui.Absenderkreis
import de.rustymail.app.ui.Symbole
import de.rustymail.app.ui.kurzeZeit
import de.rustymail.app.ui.texts
import de.rustymail.app.ui.wannLesbar
import de.rustymail.app.ui.zusatzfarben
import de.rustymail.core.ThreadSummary
import java.time.Instant
import java.time.ZonedDateTime

/** Eine Gesprächszeile. Ungelesenes fett und mit Punkt. */
@Composable
internal fun Zeile(
    zeile: ThreadSummary,
    entwurf: Boolean,
    gewaehlt: Boolean = false,
    /** Its menu is open. */
    held: Boolean = false,
    touch: RowTouch,
) {
    val auswaehlen = stringResource(R.string.select)
    val more = stringResource(R.string.more)
    val ausgewaehlt = stringResource(R.string.row_selected)
    Row(
        Modifier
            .fillMaxWidth()
            .background(
                when {
                    gewaehlt -> MaterialTheme.colorScheme.secondaryContainer
                    held -> MaterialTheme.colorScheme.surfaceContainerHighest
                    else -> MaterialTheme.colorScheme.surface
                },
            ).combinedClickable(onClick = touch.open, onLongClick = touch.hold, onLongClickLabel = more)
            .semantics {
                if (gewaehlt) contentDescription = ausgewaehlt
                customActions =
                    listOf(
                        CustomAccessibilityAction(auswaehlen) {
                            touch.select()
                            true
                        },
                    )
            },
        verticalAlignment = Alignment.Top,
    ) {
        SelectSpot(zeile, gewaehlt, touch)
        Column(Modifier.weight(1f).padding(start = 6.dp, end = 16.dp, top = 10.dp, bottom = 10.dp)) {
            Kopf(zeile, entwurf)
            Betreff(zeile)
            zeile.snoozedUntil?.let { Weckzeit(it) }
            if (zeile.preview.isNotBlank()) {
                Text(
                    zeile.preview,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/**
 * The dot and the circle: a tap there selects (#12058). Larger than the circle, so that a
 * finger hits it. A screen reader has "select" as an action of the row instead.
 */
@Composable
private fun SelectSpot(
    row: ThreadSummary,
    selected: Boolean,
    touch: RowTouch,
) {
    Row(
        Modifier
            .clearAndSetSemantics {}
            // No ripple: the tick in the circle is the answer.
            .combinedClickable(
                interactionSource = null,
                indication = null,
                onLongClick = touch.hold,
                onClick = touch.select,
            ).padding(start = 6.dp, end = 6.dp, top = 10.dp, bottom = 10.dp),
    ) {
        // Mittig neben dem Kreis, der 40 dp hoch ist.
        Box(Modifier.padding(top = 16.dp).size(8.dp)) {
            if (row.unread) {
                Box(Modifier.size(8.dp).background(zusatzfarben.ungelesen, CircleShape))
            }
        }
        Spacer(Modifier.width(6.dp))
        Absenderkreis(row.senderAvatar, selected)
    }
}

/** Ob beantwortet, wer, wie viele Nachrichten, wann. */
@Composable
private fun Kopf(
    zeile: ThreadSummary,
    entwurf: Boolean,
) {
    val gewicht = if (zeile.unread) FontWeight.Bold else FontWeight.Normal
    Row(verticalAlignment = Alignment.CenterVertically) {
        // In front of the names, as on the desktop and on iOS: always at the
        // same spot, however long the names are.
        if (zeile.answered) {
            Icon(
                Symbole.Antworten,
                contentDescription = stringResource(R.string.answered),
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(end = 4.dp).size(16.dp),
            )
        }
        Text(
            text =
                beteiligte(
                    zeile,
                    entwurf,
                    stringResource(R.string.draft),
                    stringResource(R.string.unknown_participants),
                ),
            fontWeight = gewicht,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (zeile.count > 1u) CountBadge(zeile.count)
        Spacer(Modifier.width(8.dp))
        Text(
            kurzeZeit(texts(), zeile.lastMessageAt),
            style = MaterialTheme.typography.labelMedium,
            fontWeight = gewicht,
            color = with(MaterialTheme.colorScheme) { if (zeile.unread) primary else onSurfaceVariant },
        )
    }
}

/** Betreff, Anhang, Stern. */
@Composable
private fun Betreff(zeile: ThreadSummary) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            zeile.subject,
            fontWeight = if (zeile.unread) FontWeight.Bold else FontWeight.Normal,
            style = MaterialTheme.typography.bodyMedium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (zeile.hasAttachment) {
            Icon(
                Symbole.Anhang,
                contentDescription = stringResource(R.string.filter_with_attachment),
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(16.dp),
            )
        }
        if (zeile.flagged) {
            Icon(
                Icons.Filled.Star,
                contentDescription = stringResource(R.string.filter_flagged),
                tint = zusatzfarben.stern,
                modifier = Modifier.size(16.dp),
            )
        }
    }
}

private fun beteiligte(
    zeile: ThreadSummary,
    entwurf: Boolean,
    entwurfWort: String,
    unbekannt: String,
): String {
    val namen = zeile.participants.joinToString(", ")
    return when {
        // Der Kern nennt Entwürfe schon „An: …", wie auf dem Desktop.
        entwurf -> namen.ifEmpty { entwurfWort }

        namen.isEmpty() -> unbekannt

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
            stringResource(R.string.until, wannLesbar(texts(), Instant.ofEpochMilli(bis).atZone(jetzt.zone), jetzt)),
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
    val beschreibung = pluralStringResource(R.plurals.message_count, count.toInt(), count.toInt())
    Surface(
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
        shape = MaterialTheme.shapes.extraSmall,
        modifier =
            Modifier
                .padding(start = 6.dp)
                .semantics { contentDescription = beschreibung },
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
