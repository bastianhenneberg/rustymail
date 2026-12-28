package de.rustymail.app.lesen

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.kern.AttachmentPlace
import de.rustymail.app.ui.Absenderkreis
import de.rustymail.app.ui.Texts
import de.rustymail.app.ui.clockTime
import de.rustymail.app.ui.dateFormat
import de.rustymail.app.ui.texts
import de.rustymail.core.Address
import de.rustymail.core.MessageInfo
import de.rustymail.core.SenderAvatar
import java.time.LocalDate

/*
 * The conversation as a timeline (#11776, after the desktop's #11760): a line
 * runs through the sender circles from the first message to the last. Where
 * the day changes, a row with the date sits on the line, and the messages
 * below it carry only the time; the first one has it in that row (#12048).
 */

/** The sender circle in the conversation; a little smaller than in the list. */
internal val AVATAR = 36.dp

/** Where the line runs: the middle of the sender circle (16 dp margin + half of [AVATAR]). */
internal val RAIL_X = 16.dp + AVATAR / 2

/** Where the text beside the circle starts. */
internal val CONTENT_START = 16.dp + AVATAR + 12.dp

private val RAIL_WIDTH = 2.dp
private val DOT = 8.dp

/**
 * Draws the line behind an entry: from the top to [middle] (the circle's
 * centre, measured from the top) and from there to the bottom. The first entry
 * has no upper piece, the last none below.
 */
internal fun Modifier.rail(
    color: Color,
    first: Boolean,
    last: Boolean,
    middle: Dp,
): Modifier =
    drawBehind {
        val x = RAIL_X.toPx()
        val width = RAIL_WIDTH.toPx()
        val centre = middle.toPx()
        if (!first) drawLine(color, Offset(x, 0f), Offset(x, centre), width)
        if (!last) drawLine(color, Offset(x, centre), Offset(x, size.height), width)
    }

/** The colour of the line: quiet, like a divider. */
@Composable
internal fun railColor(): Color = MaterialTheme.colorScheme.outlineVariant

/** „Heute“, „Gestern“, „Montag, 21. Dezember“; another year with the year. In the app's language. */
internal fun dayName(
    texts: Texts,
    date: LocalDate,
    today: LocalDate = LocalDate.now(),
): String =
    when {
        date == today -> texts.get(R.string.today)
        date == today.minusDays(1) -> texts.get(R.string.yesterday)
        date.year == today.year -> texts.dateFormat(R.string.day_this_year_pattern).format(date)
        else -> texts.dateFormat(R.string.day_other_year_pattern).format(date)
    }

/**
 * A day row: a dot on the line, the date beside it, and the [time] of the open
 * message right below, which then needs no line for it (#12048). A heading for
 * screen readers.
 */
@Composable
internal fun DayRow(
    day: Eintrag.Day,
    first: Boolean,
    last: Boolean,
    time: Long? = null,
) {
    val line = railColor()
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = DAY_ROW)
            .rail(line, first, last, middle = DAY_ROW / 2)
            .semantics { heading() },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.padding(start = RAIL_X - DOT / 2).size(DOT).background(line, CircleShape))
        Text(
            dayName(texts(), day.date),
            style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(start = CONTENT_START - RAIL_X - DOT / 2),
        )
        time?.let {
            Text(
                " · " + clockTime(texts(), it),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

private val DAY_ROW = 36.dp

/**
 * Where the view scrolls when the conversation opens (index in [entries]): to
 * the first unread message, otherwise to the newest — where one reads on. If
 * its day row stands right above it, to that, so the date is in view.
 */
internal fun scrollTarget(entries: List<Eintrag>): Int? {
    val messages = entries.mapNotNull { (it as? Eintrag.Offen)?.nachricht ?: (it as? Eintrag.Zu)?.nachricht }
    val target = messages.firstOrNull { it.unread } ?: messages.maxByOrNull { it.sentAt }
    val index = entries.indexOfFirst { it.kennung == target?.id }
    return when {
        index < 0 -> null
        entries.getOrNull(index - 1) is Eintrag.Day -> index - 1
        else -> index
    }
}

/** What an open message needs from the screen: fold, images, links. */
internal data class MessageTools(
    val umklappen: ((Stapel) -> Stapel) -> Unit,
    val bilder: Bilderquelle,
    val verweis: (String) -> Unit,
    val attachments: AttachmentActions,
    /** The attachment being fetched for another app. */
    val busy: String? = null,
    val place: AttachmentPlace = AttachmentPlace.ABOVE,
)

internal fun messageTools(
    actions: GespraechAktionen,
    images: Bilderquelle,
    look: ReadingLook,
    link: (String) -> Unit,
) = MessageTools(actions::umklappen, images, link, actions, look.attachmentBusy, look.attachmentPlace)

/** How the conversation is shown: the order (per device), the senders' circles, the assistant's suggestion. */
data class ReadingLook(
    val newestFirst: Boolean = false,
    /** The core's `senderAvatar`; nothing in tests without the core. */
    val avatar: (Address) -> SenderAvatar? = { null },
    val summary: SummaryState = SummaryState(),
    val suggestions: ConversationSuggestions = ConversationSuggestions(),
    val attachmentBusy: String? = null,
    /** Per device, like the order. */
    val attachmentPlace: AttachmentPlace = AttachmentPlace.ABOVE,
)

/**
 * The timeline in the chosen order. Newest first turns the days around and,
 * within each day, its messages; the day row stays above its day.
 */
internal fun inOrder(
    entries: List<Eintrag>,
    newestFirst: Boolean,
): List<Eintrag> {
    if (!newestFirst) return entries
    val days = mutableListOf<MutableList<Eintrag>>()
    for (entry in entries) {
        if (entry is Eintrag.Day || days.isEmpty()) days += mutableListOf<Eintrag>()
        days.last() += entry
    }
    return days.asReversed().flatMap { day ->
        day.filterIsInstance<Eintrag.Day>() + day.filterNot { it is Eintrag.Day }.asReversed()
    }
}

/** Where an entry sits on the line, and the circle of its sender. */
internal data class RailPlace(
    val first: Boolean,
    val last: Boolean,
    val avatar: SenderAvatar? = null,
    /** The day row right above carries the time already. */
    val timeAbove: Boolean = false,
)

/** The sender's circle on the line. Own messages wear a ring in the colour of „Du“. */
@Composable
internal fun Verlaufskreis(
    nachricht: MessageInfo,
    avatar: SenderAvatar?,
) {
    val ring =
        MaterialTheme.colorScheme.primary
            .takeIf { nachricht.fromMe }
            ?.copy(alpha = RINGKRAFT)
    Absenderkreis(avatar, size = AVATAR, ring = ring)
}

/** Own messages lie on a breath of the colour of „Du“, as on the desktop. */
@Composable
internal fun ownBackground(nachricht: MessageInfo): Color {
    if (!nachricht.fromMe) return Color.Transparent
    val farben = MaterialTheme.colorScheme
    val dark = farben.background.luminance() < HALF
    return farben.primary.copy(alpha = if (dark) OWN_DARK else OWN_LIGHT)
}

/** Space above a card, and where the circle's centre lies. */
internal val CARD_TOP = 12.dp
internal val CARD_MIDDLE = CARD_TOP + AVATAR / 2
internal val BUNDLE_ROW = 48.dp

private const val RINGKRAFT = 0.55f
private const val OWN_LIGHT = 0.045f
private const val OWN_DARK = 0.07f
private const val HALF = 0.5f
