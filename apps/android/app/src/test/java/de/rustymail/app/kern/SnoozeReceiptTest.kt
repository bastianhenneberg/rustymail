package de.rustymail.app.kern

import de.rustymail.app.XmlTexts
import de.rustymail.app.ui.Texts
import de.rustymail.core.MoveReceipt
import org.junit.Assert.assertEquals
import org.junit.Test

class SnoozeReceiptTest {
    private fun sentence(
        texts: Texts,
        threads: Int,
        until: String,
    ) = snoozeReceipt(
        texts,
        MoveReceipt("k1/INBOX", "k1/Schlummern", threads.toUInt(), listOf("<m@x>"), 0u, null, true),
        until,
    ).text

    @Test
    fun the_verb_follows_the_number() {
        assertEquals("1 Gespräch schlummert bis morgen", sentence(XmlTexts.GERMAN, 1, "morgen"))
        assertEquals("3 Gespräche schlummern bis morgen", sentence(XmlTexts.GERMAN, 3, "morgen"))
        assertEquals("1 conversation snoozed until tomorrow", sentence(XmlTexts.ENGLISH, 1, "tomorrow"))
        assertEquals("3 conversations snoozed until tomorrow", sentence(XmlTexts.ENGLISH, 3, "tomorrow"))
    }
}
