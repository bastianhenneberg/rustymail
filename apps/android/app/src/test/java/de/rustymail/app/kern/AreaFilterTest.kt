package de.rustymail.app.kern

import de.rustymail.app.konto
import de.rustymail.core.AccountArea
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class AreaFilterTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun the_choice_survives_a_restart() {
        val file = folder.root.resolve("area")
        assertEquals(AreaFilter.ALL, AreaFilterChoice(file).filter)
        for (choice in AreaFilter.entries.reversed()) {
            AreaFilterChoice(file).set(choice)
            assertEquals(choice, AreaFilterChoice(file).filter)
        }
    }

    /** Counter-check: nothing may vanish because of a word nobody knows. */
    @Test
    fun an_unknown_word_shows_everything() {
        val file = folder.root.resolve("area")
        file.writeText("sideways")
        assertEquals(AreaFilter.ALL, AreaFilterChoice(file).filter)
    }

    /** The desktop reads and writes the same words. */
    @Test
    fun the_words_are_those_of_the_desktop() {
        assertEquals(listOf("all", "private", "business"), AreaFilter.entries.map { it.word })
    }

    @Test
    fun each_choice_shows_its_accounts() {
        val accounts = listOf(konto("home"), konto("work").copy(area = AccountArea.BUSINESS), konto("club"))
        val shown = AreaFilter.entries.associateWith { filter -> accounts.filter(filter::shows).map { it.id } }
        assertEquals(listOf("home", "work", "club"), shown[AreaFilter.ALL])
        assertEquals(listOf("home", "club"), shown[AreaFilter.PRIVATE])
        assertEquals(listOf("work"), shown[AreaFilter.BUSINESS])
    }
}
