package de.rustymail.app.kern

import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ReadingOrderTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun the_choice_survives_a_restart() {
        val file = folder.root.resolve("reading_order")
        assertEquals(ReadingOrder.OLDEST_FIRST, ReadingOrderChoice(file).order.value)
        ReadingOrderChoice(file).set(ReadingOrder.NEWEST_FIRST)
        assertEquals(ReadingOrder.NEWEST_FIRST, ReadingOrderChoice(file).order.value)
    }

    /** Counter-check: an unknown word (a later version's) is oldest first, not a crash. */
    @Test
    fun an_unknown_word_is_oldest_first() {
        val file = folder.root.resolve("reading_order")
        file.writeText("sideways")
        assertEquals(ReadingOrder.OLDEST_FIRST, ReadingOrderChoice(file).order.value)
    }
}
