package de.rustymail.app.lesen

import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.kern.Anhanginhalt
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import org.junit.Assert.assertEquals
import org.junit.Test

/** Was die Blätter eines Gesprächs vom Kern bekommen. */
class MailbilderTest {
    private val geholt = mutableListOf<String>()

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override suspend fun inlineBild(
                nachrichtId: String,
                contentId: String,
            ): Anhanginhalt {
                geholt += "$nachrichtId cid:$contentId"
                if (contentId == "fehlt") throw Fehler.NichtGefunden("Bild")
                return Anhanginhalt("logo.png", "image/png", byteArrayOf(1))
            }

            override suspend fun fremdesBild(adresse: String): Anhanginhalt {
                geholt += adresse
                return Anhanginhalt("p.gif", "image/gif", byteArrayOf(2))
            }
        }

    private val bilder = Mailbilder(quelle(kern))
    private val pixel = "https://tracker.example/p.gif"

    @Test
    fun fremde_bilder_holt_der_kern_erst_nach_zustimmung_und_nur_fuer_diese_nachricht() {
        assertEquals(403, bilder.anfrage("n1", pixel).status)
        assertEquals(emptyList<String>(), geholt)

        bilder.erlauben("n1")
        assertEquals(200, bilder.anfrage("n1", pixel).status)
        assertEquals(403, bilder.anfrage("n2", pixel).status)
        assertEquals(listOf(pixel), geholt)
    }

    @Test
    fun inline_bilder_kommen_aus_der_eigenen_nachricht_und_ein_fehler_ist_eine_ablehnung() {
        assertEquals(200, bilder.anfrage("n2", "https://cid.rustymail.invalid/logo").status)
        assertEquals(403, bilder.anfrage("n2", "https://cid.rustymail.invalid/fehlt").status)
        assertEquals(listOf("n2 cid:logo", "n2 cid:fehlt"), geholt)
    }
}
