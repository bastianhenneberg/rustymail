package de.rustymail.app.postfach

import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTouchInput
import de.rustymail.app.konto
import de.rustymail.app.ordner
import de.rustymail.app.zeile
import de.rustymail.core.FolderRole
import de.rustymail.core.ThreadSummary
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.lang.reflect.Proxy

/**
 * Several conversations leave the list at once (#11980): the first row in
 * sight that stays keeps its place on the screen.
 */
@RunWith(RobolectricTestRunner::class)
class ListPositionTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val all = (1..60).map { row(it) }
    private var state by mutableStateOf(
        PostfachZustand(
            konten = listOf(konto()),
            kontoId = "k1",
            ordner = listOf(ordner("INBOX", FolderRole.INBOX)),
            ordnerId = "k1/INBOX",
            zeilen = all,
            laedt = false,
        ),
    )

    /** How far a subject is from the top of the list when its row begins there. */
    private var atTheEdge = 0

    private fun row(number: Int) = zeile("t$number", betreff = "Mail $number", am = 100_000L - number)

    /** Scrolled so that the top edge cuts through mail 21. */
    private fun showScrolled() {
        // No action matters here; the rows leave through [state].
        val actions =
            Proxy.newProxyInstance(javaClass.classLoader, arrayOf(PostfachAktionen::class.java)) { self, method, args ->
                // Compose compares it with the one before.
                if (method.name == "equals") self === args[0] else null
            }
        compose.setContent { PostfachScreen(state, actions as PostfachAktionen) }
        val list = compose.onNode(hasScrollToIndexAction())
        list.performScrollToIndex(20)
        atTheEdge = inSight().getValue(21)
        list.performTouchInput {
            down(center)
            // Slowly and with a stop: no fling afterwards.
            repeat(8) { moveBy(Offset(0f, -5f), delayMillis = 50) }
            moveBy(Offset.Zero, delayMillis = 500)
            up()
        }
        compose.waitForIdle()
    }

    /** Number of each mail in sight and how far its subject is from the top of the list. */
    private fun inSight(): Map<Int, Int> {
        val list = compose.onNode(hasScrollToIndexAction()).fetchSemanticsNode()
        val top = list.positionInRoot.y
        return compose
            .onAllNodes(hasText("Mail ", substring = true))
            .fetchSemanticsNodes()
            .filter { it.positionInRoot.y + it.size.height > top && it.positionInRoot.y < top + list.size.height }
            .associate { node ->
                val text = node.config[SemanticsProperties.Text]
                val subject = text.first { it.text.startsWith("Mail ") }.text
                subject.removePrefix("Mail ").toInt() to (node.positionInRoot.y - top).toInt()
            }.toSortedMap()
    }

    /** What the view model does with a selection: the rows and the selection go in one step. */
    private fun remove(vararg numbers: Int) {
        state = state.copy(auswahl = numbers.map { "t$it" }.toSet())
        compose.waitForIdle()
        state = state.copy(zeilen = state.zeilen.without(*numbers), auswahl = emptySet())
        compose.waitForIdle()
    }

    private fun List<ThreadSummary>.without(vararg numbers: Int) = filter { it.threadId !in numbers.map { n -> "t$n" } }

    private fun assertStays(
        mail: Int,
        before: Map<Int, Int>,
    ) {
        assertEquals("place of mail $mail", before.getValue(mail), inSight()[mail])
    }

    @Test
    fun rows_above_and_in_the_middle_leave() {
        showScrolled()
        val before = inSight()
        assertEquals(21, before.keys.first())
        remove(5, 6, 23, 24, 25)
        assertStays(21, before)
    }

    @Test
    fun the_row_at_the_top_edge_leaves_too() {
        showScrolled()
        val before = inSight()
        remove(5, 6, 21, 22, 24)
        assertStays(23, before)
        // The next sync reads the list again: new objects, a new mail on top.
        val fresh = listOf(row(0)) + state.zeilen.map { it.copy() }
        state = state.copy(zeilen = fresh)
        compose.waitForIdle()
        assertStays(23, before)
    }

    @Test
    fun everything_in_sight_leaves() {
        showScrolled()
        val last = inSight().keys.last()
        remove(*(15..last + 2).toList().toIntArray())
        assertEquals(last + 3, inSight().keys.first())
        assertEquals(atTheEdge, inSight().values.first())
    }

    /** Half a row at the bottom stays: it goes to the top instead of being held down there. */
    @Test
    fun everything_but_half_a_row_at_the_bottom_leaves() {
        showScrolled()
        val last = inSight().keys.last()
        remove(*(15 until last).toList().toIntArray())
        assertEquals(last, inSight().keys.first())
        assertEquals(atTheEdge, inSight().values.first())
    }

    @Test
    fun rows_leave_at_the_end_of_the_list() {
        showScrolled()
        compose.onNode(hasScrollToIndexAction()).performScrollToIndex(59)
        val first = inSight().keys.first()
        remove(*(first..60).toList().toIntArray())
        assertTrue(first - 1 in inSight())
    }

    @Test
    fun undo_brings_the_rows_back_without_a_jump() {
        showScrolled()
        val before = inSight()
        remove(5, 6, 21, 22, 24)
        state = state.copy(zeilen = all)
        compose.waitForIdle()
        // Mail 20 and 19 had moved in above 23; what one looked at then stays.
        assertEquals(19, inSight().keys.first())
        assertEquals(before.keys.toList().take(3), inSight().keys.filter { it > 20 })
    }
}
