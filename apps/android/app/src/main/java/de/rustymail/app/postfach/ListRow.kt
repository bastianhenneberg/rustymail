package de.rustymail.app.postfach

import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import de.rustymail.core.ThreadSummary

/** What a row shows after holding it: the menu, or what an entry of it goes on to. */
internal enum class RowMenuStep { CLOSED, MENU, SNOOZE, MOVE }

/** What touching a row does. */
internal class RowTouch(
    /** A tap on the circle. */
    val select: () -> Unit,
    /** Holding the row; `null`: nothing. */
    val hold: (() -> Unit)?,
    val open: () -> Unit,
)

/**
 * One conversation in the list: a tap opens it, one on the circle selects it, holding opens
 * its menu, swiping its buttons. In a selection every tap selects.
 */
@Composable
internal fun ListRow(
    row: ThreadSummary,
    state: PostfachZustand,
    actions: PostfachAktionen,
    open: OpenRow,
) {
    val choosing = state.auswahl.isNotEmpty()
    val select = { actions.auswahlWechseln(row.threadId) }
    // With buttons showing, a tap puts them away and does nothing else.
    val unlessOpen = { act: () -> Unit -> if (open.threadId != null) open.threadId = null else act() }
    var menu by remember(row.threadId) { mutableStateOf(RowMenuStep.CLOSED) }
    var discarding by remember(row.threadId) { mutableStateOf(false) }
    val holdRow = {
        open.threadId = null
        menu = RowMenuStep.MENU
    }
    val touch =
        RowTouch(
            select = { unlessOpen(select) },
            // Neither in a selection nor for drafts, as on iOS: nothing of the menu fits a draft.
            hold = holdRow.takeUnless { choosing || state.istEntwuerfe },
            open = { if (choosing) select() else unlessOpen { actions.oeffnen(row) } },
        )
    val draw = @Composable {
        Box {
            Zeile(
                row,
                entwurf = state.istEntwuerfe,
                gewaehlt = row.threadId in state.auswahl,
                held = menu != RowMenuStep.CLOSED,
                touch = touch,
            )
            RowMenu(row, state, actions, menu) { menu = it }
        }
    }
    // Swiping only outside a selection.
    if (choosing) {
        draw()
    } else {
        val sides = if (state.istEntwuerfe) draftSides { discarding = true } else conversationSides(row, actions)
        SwipeRow(row.threadId, open, sides) { draw() }
    }
    if (discarding) {
        DiscardDraftsDialog(count = 1, close = { discarding = false }) {
            actions.entwuerfeVerwerfen(listOf(row.threadId))
        }
    }
}
