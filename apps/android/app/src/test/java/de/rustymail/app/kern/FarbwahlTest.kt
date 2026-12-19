package de.rustymail.app.kern

import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class FarbwahlTest {
    @get:Rule val ordner = TemporaryFolder()

    @Test
    fun ohne_datei_standard_und_die_wahl_bleibt_ueber_einen_neustart() {
        val datei = File(ordner.root, "farbschema")
        assertEquals(Farbschema.STANDARD, Farbwahl(datei).schema.value)
        val wahl = Farbwahl(datei)
        wahl.setzen(Farbschema.BIENENSTOCK)
        assertEquals(Farbschema.BIENENSTOCK, wahl.schema.value)
        assertEquals("bienenstock", datei.readText())
        assertEquals(Farbschema.BIENENSTOCK, Farbwahl(datei).schema.value)
        Farbwahl(datei).setzen(Farbschema.STANDARD)
        assertEquals(Farbschema.STANDARD, Farbwahl(datei).schema.value)
    }

    @Test
    fun ein_unbekanntes_wort_gilt_als_standard() {
        val datei = File(ordner.root, "farbschema").apply { writeText("lila\n") }
        assertEquals(Farbschema.STANDARD, Farbwahl(datei).schema.value)
    }
}
