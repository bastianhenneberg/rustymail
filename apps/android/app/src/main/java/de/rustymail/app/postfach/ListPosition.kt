package de.rustymail.app.postfach

import androidx.compose.foundation.lazy.LazyListState
import de.rustymail.core.ThreadSummary

/**
 * Rows left the list: the first one in sight that stays keeps its place.
 *
 * A lazy list holds on to its top row by key. If that very row leaves, it
 * keeps the bare index instead, and everything moves up by the rows that left
 * at and above the edge (#11980).
 *
 * To be called before the list is measured with [after]: what it says about
 * itself is still how [before] stood on the screen.
 */
internal fun LazyListState.keepPlace(
    before: List<ThreadSummary>,
    after: List<ThreadSummary>,
) {
    val inSight = layoutInfo.visibleItemsInfo
    val places = after.withIndex().associate { (index, row) -> row.threadId to index }
    val top = inSight.firstOrNull()
    // As long as the top row stays, the list holds on to it by itself.
    if (top == null || top.key in places) return
    // Half a row at the bottom is none to hold on to: The list would fill up
    // above it with what one has already scrolled past.
    val staying =
        inSight.firstOrNull { it.key in places && it.offset + it.size <= layoutInfo.viewportEndOffset }
    if (staying != null) {
        // A negative offset leaves room above the row for the ones before it.
        requestScrollToItem(places.getValue(staying.key as String), -staying.offset)
    } else {
        // Nothing in sight stays: the next row further down takes the top edge.
        val below = before.dropWhile { it.threadId != top.key }
        val next = below.firstNotNullOfOrNull { places[it.threadId] }
        requestScrollToItem(next ?: after.lastIndex.coerceAtLeast(0))
    }
}
