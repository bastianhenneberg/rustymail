package de.rustymail.app.kern

import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class AttachmentPlaceTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun the_choice_survives_a_restart() {
        val file = folder.root.resolve("attachment_place")
        assertEquals(AttachmentPlace.ABOVE, AttachmentPlaceChoice(file).place.value)
        AttachmentPlaceChoice(file).set(AttachmentPlace.BELOW)
        assertEquals(AttachmentPlace.BELOW, AttachmentPlaceChoice(file).place.value)
    }

    /** Counter-check: an unknown word (a later version's) is above, not a crash. */
    @Test
    fun an_unknown_word_is_above() {
        val file = folder.root.resolve("attachment_place")
        file.writeText("sideways")
        assertEquals(AttachmentPlace.ABOVE, AttachmentPlaceChoice(file).place.value)
    }
}
