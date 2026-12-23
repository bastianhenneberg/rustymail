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

    /** The core stopped halfway: undo stays for what moved, and the sentence says why the rest did not. */
    @Test
    fun a_move_that_stopped_halfway_says_why_and_can_be_undone() {
        val stopped =
            MoveReceipt("k1/INBOX", "k1/Archive", 2u, listOf("<m@x>"), 0u, null, false, failure = "Speicher voll")
        val receipt = quittung(XmlTexts.GERMAN, stopped, "archiviert")
        assertEquals("2 Gespräche archiviert — der Rest nicht: Speicher voll", receipt.text)
        assertEquals(stopped, receipt.verschiebung)
    }
}
