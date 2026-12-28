package de.rustymail.app.postfach

import androidx.compose.animation.core.animate
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Email
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.outlined.MailOutline
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.kern.Ziel
import de.rustymail.app.ui.SwipeColor
import de.rustymail.app.ui.Symbole
import de.rustymail.app.ui.zusatzfarben
import de.rustymail.core.ThreadSummary
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sign

/*
 * Swiping a row of the mail list, as on iOS (#12053): a short swipe opens two
 * buttons and leaves them open, a long one runs the outer button at once.
 * To the right: archive, seen/unread. To the left: delete, flag. A draft only
 * goes to the left, and discarding it asks first (#12070).
 */

/** Which row shows its buttons: one at a time. */
internal class OpenRow {
    var threadId by mutableStateOf<String?>(null)
}

/** Scrolling the [list] closes the open row. */
@Composable
internal fun rememberOpenRow(list: LazyListState): OpenRow {
    val open = remember { OpenRow() }
    LaunchedEffect(list) {
        snapshotFlow { list.isScrollInProgress }.collect { if (it) open.threadId = null }
    }
    return open
}

/** What becomes of a row when the finger leaves it. */
internal enum class SwipeEnd { CLOSED, OPEN, RUN }

/**
 * Only the distance runs an action, never the speed alone: a quick flick opens
 * the buttons. [velocity] is positive away from the resting place.
 */
internal fun swipeEnd(
    distance: Float,
    velocity: Float,
    measures: SwipeMeasures,
): SwipeEnd =
    when {
        velocity <= -measures.fling -> SwipeEnd.CLOSED
        distance >= measures.far -> SwipeEnd.RUN
        velocity >= measures.fling || distance >= measures.open * OPEN_FROM -> SwipeEnd.OPEN
        else -> SwipeEnd.CLOSED
    }

/** In pixels. */
internal data class SwipeMeasures(
    /** All buttons of the side next to each other. */
    val open: Float,
    /** From here on the outer button runs by itself: half the row, and clearly beyond the open buttons. */
    val far: Float,
    /** Per second. */
    val fling: Float,
)

internal fun Density.swipeMeasures(
    width: Int,
    buttons: Int,
): SwipeMeasures {
    val open = (BUTTON * buttons).toPx()
    return SwipeMeasures(open, maxOf(width / 2f, open + BEYOND.toPx()), FLING.toPx())
}

private class SwipeState {
    /** Positive: towards the end of the line, the buttons at its start show. */
    var offset by mutableFloatStateOf(0f)
    var width = 0

    /** The side that was open when a drag began; it cannot cross over to the buttons of the other side. */
    private var side = 0f

    /** Where the row is or is gliding to. */
    private var target = 0f

    /** On the way out: the action follows, nothing may call the row back. */
    var leaving = false
    private var gliding: Job? = null

    fun hold() {
        gliding?.cancel()
        leaving = false
        // A row that is still closing counts as closed: it is free to both sides, and what
        // was left of the way does not shorten the new swipe.
        if (target == 0f) offset = 0f
        side = sign(target)
    }

    /** [toEnd], [toStart]: whether there are buttons on the way there. */
    fun drag(
        delta: Float,
        toEnd: Boolean,
        toStart: Boolean,
    ) {
        val most = if (toEnd && side >= 0) width.toFloat() else 0f
        val least = if (toStart && side <= 0) -width.toFloat() else 0f
        offset = (offset + delta).coerceIn(least, most)
    }

    fun glide(
        scope: CoroutineScope,
        target: Float,
        then: () -> Unit = {},
    ) {
        gliding?.cancel()
        this.target = target
        gliding =
            scope.launch {
                animate(offset, target, animationSpec = spring(visibilityThreshold = 1f)) { value, _ -> offset = value }
                then()
            }
    }

    /** The finger is off: closed, open, or out and [action]. */
    fun settle(
        scope: CoroutineScope,
        velocity: Float,
        measures: SwipeMeasures,
        action: SwipeAction,
        closed: () -> Unit,
    ) {
        val direction = sign(offset)
        when (swipeEnd(abs(offset), velocity * direction, measures)) {
            SwipeEnd.CLOSED -> {
                closed()
                glide(scope, 0f)
            }

            SwipeEnd.OPEN -> {
                glide(scope, direction * measures.open)
            }

            SwipeEnd.RUN -> {
                if (action.asks) {
                    closed()
                    glide(scope, 0f)
                    action.run()
                    return
                }
                leaving = true
                glide(scope, direction * width) {
                    action.run()
                    closed()
                    // Usually the row is gone by now; where it stays, it comes back.
                    leaving = false
                    glide(scope, 0f)
                }
            }
        }
    }
}

internal class SwipeAction(
    val color: SwipeColor,
    val symbol: ImageVector,
    val text: String,
    /** Asks before anything happens: the row stays where it is. */
    val asks: Boolean = false,
    val run: () -> Unit,
)

/** What a row offers on each side, the outer one first; an empty side does not open. */
internal class SwipeSides(
    val start: List<SwipeAction>,
    val end: List<SwipeAction>,
)

/** [content] over the buttons a swipe uncovers. */
@Composable
internal fun SwipeRow(
    id: String,
    open: OpenRow,
    sides: SwipeSides,
    content: @Composable () -> Unit,
) {
    // Remembered, not saveable: the list keeps saved state per key, and a conversation that
    // "Undo" brings back would still be swiped away, and go to the archive again at once.
    val state = remember(id) { SwipeState() }
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val haptics = LocalHapticFeedback.current
    val towardsEnd by remember(state) { derivedStateOf { sign(state.offset) } }
    val side = if (towardsEnd > 0) sides.start else sides.end
    val far by remember(state, density, side.size) {
        derivedStateOf { abs(state.offset) >= density.swipeMeasures(state.width, side.size).far }
    }
    LaunchedEffect(state) {
        snapshotFlow { open.threadId }.collect {
            if (it != id && !state.leaving && state.offset != 0f) state.glide(scope, 0f)
        }
    }
    Box(
        Modifier
            .fillMaxWidth()
            .clipToBounds()
            .onSizeChanged { state.width = it.width }
            .draggable(
                rememberDraggableState { delta ->
                    val before = far
                    state.drag(delta, toEnd = sides.start.isNotEmpty(), toStart = sides.end.isNotEmpty())
                    if (far && !before) haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
                },
                Orientation.Horizontal,
                reverseDirection = LocalLayoutDirection.current == LayoutDirection.Rtl,
                onDragStarted = {
                    state.hold()
                    open.threadId = id
                },
                onDragStopped = { velocity ->
                    state.settle(scope, velocity, density.swipeMeasures(state.width, side.size), side.first()) {
                        open.threadId = null
                    }
                },
            ),
    ) {
        if (towardsEnd != 0f) {
            Buttons(side, atStart = towardsEnd > 0, onlyOuter = far, Modifier.matchParentSize().uncovered(state)) {
                open.threadId = null
            }
        }
        Box(Modifier.offset { IntOffset(state.offset.roundToInt(), 0) }) { content() }
    }
}

/** Exactly the strip the row has moved away from. */
private fun Modifier.uncovered(state: SwipeState) =
    layout { measurable, constraints ->
        val strip = abs(state.offset).roundToInt().coerceAtMost(constraints.maxWidth)
        val placeable = measurable.measure(constraints.copy(minWidth = strip, maxWidth = strip))
        layout(constraints.maxWidth, placeable.height) {
            placeable.placeRelative(if (state.offset > 0) 0 else constraints.maxWidth - strip, 0)
        }
    }

/** The outer button, the one a long swipe runs, sits at the edge. */
@Composable
private fun Buttons(
    actions: List<SwipeAction>,
    atStart: Boolean,
    onlyOuter: Boolean,
    modifier: Modifier,
    close: () -> Unit,
) {
    val shown = if (onlyOuter) actions.take(1) else actions
    Row(modifier) {
        (if (atStart) shown else shown.reversed()).forEach { action ->
            Column(
                Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .clipToBounds()
                    .background(action.color.ground)
                    .clickable(role = Role.Button) {
                        action.run()
                        close()
                    },
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(action.symbol, contentDescription = null, tint = action.color.on)
                Text(
                    action.text,
                    color = action.color.on,
                    style = MaterialTheme.typography.labelSmall,
                    textAlign = TextAlign.Center,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    // As wide as when open, also while the strip is still narrower.
                    modifier = Modifier.requiredWidth(BUTTON).padding(horizontal = 2.dp),
                )
            }
        }
    }
}

/** A conversation: archive and seen/unread, delete and flag. */
@Composable
internal fun conversationSides(
    row: ThreadSummary,
    actions: PostfachAktionen,
) = SwipeSides(startActions(row, actions), endActions(row, actions))

/** A draft has no archive and no flags; [ask] puts the question. */
@Composable
internal fun draftSides(ask: () -> Unit) =
    SwipeSides(
        start = emptyList(),
        end =
            listOf(
                SwipeAction(
                    zusatzfarben.swipe.delete,
                    Icons.Filled.Delete,
                    stringResource(R.string.discard),
                    asks = true,
                    run = ask,
                ),
            ),
    )

@Composable
private fun startActions(
    row: ThreadSummary,
    actions: PostfachAktionen,
): List<SwipeAction> {
    val ids = listOf(row.threadId)
    val colors = zusatzfarben.swipe
    return listOf(
        SwipeAction(colors.archive, Symbole.Archiv, stringResource(R.string.archive)) {
            actions.wegraeumen(ids, Ziel.ARCHIV)
        },
        SwipeAction(
            colors.seen,
            if (row.unread) Icons.Outlined.MailOutline else Icons.Filled.Email,
            stringResource(if (row.unread) R.string.mark_read else R.string.mark_unread),
        ) { actions.setSeen(ids, seen = row.unread) },
    )
}

@Composable
private fun endActions(
    row: ThreadSummary,
    actions: PostfachAktionen,
): List<SwipeAction> {
    val ids = listOf(row.threadId)
    val colors = zusatzfarben.swipe
    return listOf(
        SwipeAction(colors.delete, Icons.Filled.Delete, stringResource(R.string.delete)) {
            actions.wegraeumen(ids, Ziel.PAPIERKORB)
        },
        SwipeAction(
            colors.flag,
            if (row.flagged) Symbole.StarOutline else Icons.Filled.Star,
            stringResource(if (row.flagged) R.string.unflag else R.string.flag),
        ) { actions.setFlagged(ids, !row.flagged) },
    )
}

/** Wide enough for „Als ungelesen markieren“ on two lines. */
private val BUTTON = 84.dp
private val BEYOND = 40.dp

/** Of the way to the open buttons; from here on they open by themselves. */
private const val OPEN_FROM = 0.33f
private val FLING = 400.dp
