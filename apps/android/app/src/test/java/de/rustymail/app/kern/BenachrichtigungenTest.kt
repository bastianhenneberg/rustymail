package de.rustymail.app.kern

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class BenachrichtigungenTest {
    @get:Rule val ordner = TemporaryFolder()

    @Test
    fun ohne_datei_an_und_aus_bleibt_ueber_einen_neustart() {
        val datei = File(ordner.root, "benachrichtigungen")
        assertTrue(Benachrichtigungen(datei).an.value)
        Benachrichtigungen(datei).setzen(false)
        assertEquals("aus", datei.readText())
        assertFalse(Benachrichtigungen(datei).an.value)
        Benachrichtigungen(datei).setzen(true)
        assertTrue(Benachrichtigungen(datei).an.value)
    }

    @Test
    fun ein_unbekanntes_wort_gilt_als_an() {
        val datei = File(ordner.root, "benachrichtigungen").apply { writeText("vielleicht\n") }
        assertTrue(Benachrichtigungen(datei).an.value)
    }

    @Test
    fun gefragt_wird_einmal_gemerkt() {
        val datei = File(ordner.root, "benachrichtigungen")
        assertFalse(Benachrichtigungen(datei).gefragt)
        Benachrichtigungen(datei).gefragtMerken()
        assertTrue(Benachrichtigungen(datei).gefragt)
    }
}
