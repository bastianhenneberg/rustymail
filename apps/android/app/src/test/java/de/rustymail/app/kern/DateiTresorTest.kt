package de.rustymail.app.kern

import de.rustymail.kern.Fehler
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.security.GeneralSecurityException

class DateiTresorTest {
    @get:Rule val ordner = TemporaryFolder()

    /** Kehrt die Bytes um und hängt eine Marke an; ohne Marke „passt der Schlüssel nicht“. */
    private val attrappe =
        object : Versiegler {
            override fun versiegeln(klartext: ByteArray) = klartext.reversedArray() + MARKE

            override fun oeffnen(versiegelt: ByteArray): ByteArray {
                if (versiegelt.lastOrNull() != MARKE) throw GeneralSecurityException("falscher Schlüssel")
                return versiegelt.copyOf(versiegelt.size - 1).reversedArray()
            }
        }

    private fun tresor() = DateiTresor(ordner.root.resolve("tresor"), attrappe)

    @Test
    fun geschriebenes_kommt_wieder_heraus_und_liegt_nicht_im_klartext() {
        tresor().schreib("konto:1:zugang", "geheim")
        assertEquals("geheim", tresor().lies("konto:1:zugang"))
        val dateien =
            ordner.root
                .resolve("tresor")
                .listFiles()
                .orEmpty()
        assertEquals(1, dateien.size)
        assertFalse(String(dateien.single().readBytes()).contains("geheim"))
    }

    @Test
    fun unbekannte_kennung_ist_kein_fehler_sondern_nichts() {
        assertNull(tresor().lies("konto:2:zugang"))
    }

    @Test
    fun ueberschreiben_und_loeschen() {
        val tresor = tresor()
        tresor.schreib("konto:1:zugang", "alt")
        tresor.schreib("konto:1:zugang", "neu")
        assertEquals("neu", tresor.lies("konto:1:zugang"))
        tresor.loesche("konto:1:zugang")
        assertNull(tresor.lies("konto:1:zugang"))
        // Zweimal löschen schadet nicht.
        tresor.loesche("konto:1:zugang")
    }

    @Test
    fun aehnliche_kennungen_teilen_sich_keine_datei() {
        val tresor = tresor()
        tresor.schreib("konto:a/b:zugang", "eins")
        tresor.schreib("konto:a_b:zugang", "zwei")
        assertEquals("eins", tresor.lies("konto:a/b:zugang"))
        assertEquals("zwei", tresor.lies("konto:a_b:zugang"))
    }

    @Test
    fun ein_unpassender_schluessel_wird_ein_speicherfehler_des_kerns() {
        val tresor = tresor()
        tresor.schreib("konto:1:zugang", "geheim")
        ordner.root
            .resolve("tresor")
            .listFiles()
            .orEmpty()
            .single()
            .writeBytes(byteArrayOf(1, 2, 3))
        assertThrows(Fehler.Speicher::class.java) { tresor.lies("konto:1:zugang") }
    }

    private companion object {
        const val MARKE: Byte = 0x7f
    }
}
