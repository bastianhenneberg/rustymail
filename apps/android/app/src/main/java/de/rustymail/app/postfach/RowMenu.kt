package de.rustymail.app.postfach

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Email
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.outlined.MailOutline
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.kern.Ziel
import de.rustymail.app.ui.SchlummerMenue
import de.rustymail.app.ui.Symbole
import de.rustymail.core.ComposeKind
import de.rustymail.core.ThreadSummary

/** The menu of one conversation in the list: the entries of iOS' `contextMenu`, in its order (#12058). */
@Composable
internal fun RowMenu(
    row: ThreadSummary,
    state: PostfachZustand,
    actions: PostfachAktionen,
    step: RowMenuStep,
    go: (RowMenuStep) -> Unit,
) {
    val ids = listOf(row.threadId)
    val close = { go(RowMenuStep.CLOSED) }
    DropdownMenu(expanded = step == RowMenuStep.MENU, onDismissRequest = close, offset = BESIDE_THE_CIRCLE) {
        Answers { kind ->
            close()
            actions.answer(row.threadId, kind)
        }
        HorizontalDivider()
        Marks(row) { act ->
            close()
            actions.act()
        }
        HorizontalDivider()
        Entry(R.string.snooze, Symbole.Wecker) { go(RowMenuStep.SNOOZE) }
        Entry(R.string.move_to, Symbole.Ordner) { go(RowMenuStep.MOVE) }
        Entry(R.string.archive, Symbole.Archiv) {
            close()
            actions.wegraeumen(ids, Ziel.ARCHIV)
        }
        // In the spam folder itself it would move nowhere.
        state.spamFolder?.takeIf { it.id != state.ordnerId }?.let { spam ->
            Entry(R.string.mark_spam, Symbole.Spam) {
                close()
                actions.verschieben(ids, spam.id)
            }
        }
        Entry(R.string.delete, Icons.Filled.Delete) {
            close()
            actions.wegraeumen(ids, Ziel.PAPIERKORB)
        }
    }
    SchlummerMenue(step == RowMenuStep.SNOOZE, close) { until -> actions.schlummern(ids, until) }
    if (step == RowMenuStep.MOVE) {
        Ordnerwahl(filingPlaces(state.ordner, from = state.ordnerId), close) { actions.verschieben(ids, it) }
    }
}

@Composable
private fun Answers(answer: (ComposeKind) -> Unit) {
    Entry(R.string.reply, Symbole.Antworten) { answer(ComposeKind.REPLY) }
    Entry(R.string.reply_all, Symbole.AllenAntworten) { answer(ComposeKind.REPLY_ALL) }
    Entry(R.string.forward, Symbole.Weiterleiten) { answer(ComposeKind.FORWARD) }
}

@Composable
private fun Marks(
    row: ThreadSummary,
    act: (PostfachAktionen.() -> Unit) -> Unit,
) {
    val ids = listOf(row.threadId)
    if (row.unread) {
        Entry(R.string.mark_read, Icons.Outlined.MailOutline) { act { setSeen(ids, seen = true) } }
    } else {
        Entry(R.string.mark_unread, Icons.Filled.Email) { act { setSeen(ids, seen = false) } }
    }
    if (row.flagged) {
        Entry(R.string.unflag, Symbole.StarOutline) { act { setFlagged(ids, flagged = false) } }
    } else {
        Entry(R.string.flag, Icons.Filled.Star) { act { setFlagged(ids, flagged = true) } }
    }
}

@Composable
private fun Entry(
    text: Int,
    symbol: ImageVector,
    choose: () -> Unit,
) {
    DropdownMenuItem(
        text = { Text(stringResource(text)) },
        leadingIcon = { Icon(symbol, contentDescription = null) },
        onClick = choose,
    )
}

/** The menu starts where the text of the row does. */
private val BESIDE_THE_CIRCLE = DpOffset(72.dp, 0.dp)
