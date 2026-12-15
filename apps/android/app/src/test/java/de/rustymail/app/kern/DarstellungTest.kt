package de.rustymail.app.kern

import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class DarstellungTest {
    @get:Rule val ordner = TemporaryFolder()

    @Test
    fun ohne_datei_wie_das_system_und_die_wahl_bleibt_ueber_einen_neustart() {
        val datei = File(ordner.root, "darstellung")
        assertEquals(Modus.SYSTEM, Darstellung(datei).modus.value)
        Darstellung(datei).setzen(Modus.DUNKEL)
        assertEquals("dunkel", datei.readText())
        assertEquals(Modus.DUNKEL, Darstellung(datei).modus.value)
    }

    @Test
    fun ein_unbekanntes_wort_gilt_als_system() {
        val datei = File(ordner.root, "darstellung").apply { writeText("lila\n") }
        assertEquals(Modus.SYSTEM, Darstellung(datei).modus.value)
    }
}
