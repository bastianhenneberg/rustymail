package de.rustymail.app.kern

import de.rustymail.app.XmlTexts
import de.rustymail.core.CoreException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.security.GeneralSecurityException
import java.security.ProviderException
import java.util.concurrent.atomic.AtomicInteger
import javax.crypto.AEADBadTagException
import javax.crypto.IllegalBlockSizeException
import kotlin.concurrent.thread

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

    private fun tresor() = tresor(attrappe)

    @Test
    fun geschriebenes_kommt_wieder_heraus_und_liegt_nicht_im_klartext() {
        tresor().write("konto:1:zugang", "geheim")
        assertEquals("geheim", tresor().read("konto:1:zugang"))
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
        assertNull(tresor().read("konto:2:zugang"))
    }

    @Test
    fun ueberschreiben_und_loeschen() {
        val tresor = tresor()
        tresor.write("konto:1:zugang", "alt")
        tresor.write("konto:1:zugang", "neu")
        assertEquals("neu", tresor.read("konto:1:zugang"))
        tresor.delete("konto:1:zugang")
        assertNull(tresor.read("konto:1:zugang"))
        // Zweimal löschen schadet nicht.
        tresor.delete("konto:1:zugang")
    }

    @Test
    fun aehnliche_kennungen_teilen_sich_keine_datei() {
        val tresor = tresor()
        tresor.write("konto:a/b:zugang", "eins")
        tresor.write("konto:a_b:zugang", "zwei")
        assertEquals("eins", tresor.read("konto:a/b:zugang"))
        assertEquals("zwei", tresor.read("konto:a_b:zugang"))
    }

    @Test
    fun ein_unpassender_schluessel_wird_ein_speicherfehler_des_kerns() {
        val tresor = tresor()
        tresor.write("konto:1:zugang", "geheim")
        ordner.root
            .resolve("tresor")
            .listFiles()
            .orEmpty()
            .single()
            .writeBytes(byteArrayOf(1, 2, 3))
        val fehler = assertThrows(CoreException.Store::class.java) { tresor.read("konto:1:zugang") }
        // Der Grund steht hinter dem Satz des Kerns: ein Mensch liest ihn.
        assertEquals("Zugangsdaten nicht lesbar: GeneralSecurityException", fehler.reason)
    }

    /** Scheitert [male]mal mit [fehler], dann geht es. */
    private fun klemmend(
        male: Int,
        fehler: () -> Exception,
    ) = object : Versiegler by attrappe {
        var versuche = 0

        override fun oeffnen(versiegelt: ByteArray): ByteArray {
            if (versuche++ < male) throw fehler()
            return attrappe.oeffnen(versiegelt)
        }
    }

    private fun tresor(
        versiegler: Versiegler,
        melden: (Exception) -> Unit = {},
    ) = DateiTresor(ordner.root.resolve("tresor"), versiegler, XmlTexts.GERMAN, melden, warten = {})

    /** #1942: Der erste Vorgang nach dem Start wurde verdrängt, das Geheimnis ist in Ordnung. */
    @Test
    fun ein_kurz_klemmender_keystore_wird_noch_einmal_gefragt() {
        tresor().write("konto:1:zugang", "geheim")
        for (fehler in listOf({ IllegalBlockSizeException() }, { ProviderException("belegt") })) {
            val gemeldet = mutableListOf<Exception>()
            assertEquals("geheim", tresor(klemmend(2, fehler), gemeldet::add).read("konto:1:zugang"))
            assertEquals(2, gemeldet.size)
        }
    }

    @Test
    fun ein_dauerhaft_klemmender_keystore_wird_ein_speicherfehler_des_kerns() {
        tresor().write("konto:1:zugang", "geheim")
        val versiegler = klemmend(Int.MAX_VALUE) { ProviderException("belegt") }
        assertThrows(CoreException.Store::class.java) { tresor(versiegler).read("konto:1:zugang") }
        assertEquals(6, versiegler.versuche)
    }

    @Test
    fun bei_falschem_schluessel_wird_nicht_gewartet() {
        tresor().write("konto:1:zugang", "geheim")
        val versiegler = klemmend(Int.MAX_VALUE) { AEADBadTagException() }
        assertThrows(CoreException.Store::class.java) { tresor(versiegler).read("konto:1:zugang") }
        assertEquals(1, versiegler.versuche)
    }

    @Test
    fun der_keystore_bekommt_nie_zwei_vorgaenge_zugleich() {
        tresor().write("konto:1:zugang", "geheim")
        val offen = AtomicInteger()
        val hoechstens = AtomicInteger()
        val tresor =
            tresor(
                object : Versiegler by attrappe {
                    override fun oeffnen(versiegelt: ByteArray): ByteArray {
                        hoechstens.accumulateAndGet(offen.incrementAndGet(), ::maxOf)
                        Thread.sleep(5)
                        offen.decrementAndGet()
                        return attrappe.oeffnen(versiegelt)
                    }
                },
            )
        List(8) { thread { tresor.read("konto:1:zugang") } }.forEach { it.join() }
        assertEquals(1, hoechstens.get())
    }

    private companion object {
        const val MARKE: Byte = 0x7f
    }
}
