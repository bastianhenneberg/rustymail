package de.rustymail.app.kern

import androidx.compose.material3.Typography
import androidx.compose.ui.text.font.FontFamily
import de.rustymail.app.ui.forMail
import de.rustymail.app.ui.web
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class MailFontTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun the_choice_survives_a_restart() {
        val file = folder.root.resolve("mailschrift")
        assertEquals(MailFont.SANS_SERIF, MailFontChoice(file).font.value)
        MailFontChoice(file).set(MailFont.SERIF)
        assertEquals(MailFont.SERIF, MailFontChoice(file).font.value)
        // The desktop's word, so a file copied over means the same.
        assertEquals("serif", file.readText().trim())
    }

    /** Counter-check: an unknown word is sans-serif, not a crash. */
    @Test
    fun an_unknown_word_is_sans_serif() {
        val file = folder.root.resolve("mailschrift")
        file.writeText("fraktur")
        assertEquals(MailFont.SANS_SERIF, MailFontChoice(file).font.value)
    }

    @Test
    fun the_views_get_the_family() {
        assertEquals("serif", MailFont.SERIF.web)
        assertEquals("sans-serif", MailFont.SANS_SERIF.web)
        val app = Typography()
        assertSame(app, app.forMail(MailFont.SANS_SERIF))
        assertEquals(FontFamily.Serif, app.forMail(MailFont.SERIF).bodyLarge.fontFamily)
    }
}
