package de.rustymail.app.ui

import de.rustymail.app.XmlTexts
import org.junit.Assert.assertEquals
import org.junit.Test
import java.time.ZoneOffset

class ZeitTest {
    // 15.12.2026, 10:00 UTC
    private val jetzt = 1_797_328_800_000L
    private val stunde = 3_600_000L
    private val tag = 24 * stunde

    @Test
    fun heute_die_uhrzeit_dieses_jahr_der_tag_sonst_das_datum() {
        assertEquals("08:00", kurzeZeit(XmlTexts.GERMAN, jetzt - 2 * stunde, jetzt, ZoneOffset.UTC))
        assertEquals("1. Dez.", kurzeZeit(XmlTexts.GERMAN, jetzt - 14 * tag, jetzt, ZoneOffset.UTC))
        assertEquals("15.12.25", kurzeZeit(XmlTexts.GERMAN, jetzt - 365 * tag, jetzt, ZoneOffset.UTC))
    }

    @Test
    fun ueber_der_nachricht_ausgeschrieben() {
        assertEquals("15. Dezember 2026, 10:00", langeZeit(XmlTexts.GERMAN, jetzt, ZoneOffset.UTC))
    }

    @Test
    fun english_in_english() {
        val en = XmlTexts.ENGLISH
        assertEquals("08:00", kurzeZeit(en, jetzt - 2 * stunde, jetzt, ZoneOffset.UTC))
        assertEquals("1 Dec", kurzeZeit(en, jetzt - 14 * tag, jetzt, ZoneOffset.UTC))
        assertEquals("15/12/25", kurzeZeit(en, jetzt - 365 * tag, jetzt, ZoneOffset.UTC))
        assertEquals("15 December 2026, 10:00", langeZeit(en, jetzt, ZoneOffset.UTC))
        assertEquals("15 Dec 2026 at 10:00", zitatZeit(en, jetzt, ZoneOffset.UTC))
    }
}
