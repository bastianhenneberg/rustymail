package de.rustymail.app.ui

import de.rustymail.app.XmlTexts
import org.junit.Assert.assertEquals
import org.junit.Test
import java.time.ZonedDateTime

class VorschlagTest {
    private fun zeit(text: String) = ZonedDateTime.parse(text)

    @Test
    fun dienstagmittag_alle_drei_wie_auf_dem_desktop() {
        val liste = vorschlaege(XmlTexts.GERMAN, zeit("2026-12-15T12:00+01:00[Europe/Berlin]"))
        assertEquals(
            listOf("Heute Abend" to "18:00", "Morgen früh" to "morgen 08:00", "Nächste Woche" to "Mo 21.12. 08:00"),
            liste.map { it.name to it.wann },
        )
        assertEquals(zeit("2026-12-15T18:00+01:00[Europe/Berlin]").toInstant().toEpochMilli(), liste[0].bis)
    }

    @Test
    fun abends_kein_heute_abend_mehr() {
        val liste = vorschlaege(XmlTexts.GERMAN, zeit("2026-12-15T17:30+01:00[Europe/Berlin]"))
        assertEquals(listOf("Morgen früh", "Nächste Woche"), liste.map { it.name })
    }

    @Test
    fun sonntags_ist_naechste_woche_morgen_frueh_und_steht_nur_einmal_da() {
        val liste = vorschlaege(XmlTexts.GERMAN, zeit("2026-12-20T19:00+01:00[Europe/Berlin]"))
        assertEquals(listOf("Morgen früh" to "morgen 08:00"), liste.map { it.name to it.wann })
    }

    @Test
    fun montags_ist_naechste_woche_der_naechste_montag() {
        val liste = vorschlaege(XmlTexts.GERMAN, zeit("2026-12-21T09:00+01:00[Europe/Berlin]"))
        assertEquals("Mo 28.12. 08:00", liste.last().wann)
    }

    @Test
    fun english_names_and_times() {
        val liste = vorschlaege(XmlTexts.ENGLISH, zeit("2026-12-15T12:00+01:00[Europe/Berlin]"))
        assertEquals(
            listOf("This evening" to "18:00", "Tomorrow morning" to "tomorrow 08:00", "Next week" to "Mon 21/12 08:00"),
            liste.map { it.name to it.wann },
        )
    }
}
