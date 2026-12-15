package de.rustymail.app.ui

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
        assertEquals("08:00", kurzeZeit(jetzt - 2 * stunde, jetzt, ZoneOffset.UTC))
        assertEquals("1. Dez.", kurzeZeit(jetzt - 14 * tag, jetzt, ZoneOffset.UTC))
        assertEquals("15.12.25", kurzeZeit(jetzt - 365 * tag, jetzt, ZoneOffset.UTC))
    }

    @Test
    fun ueber_der_nachricht_ausgeschrieben() {
        assertEquals("15. Dezember 2026, 10:00", langeZeit(jetzt, ZoneOffset.UTC))
    }
}
