@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.lesen

import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.kern.Anhanginhalt
import de.rustymail.kern.Bilderfreigabe
import de.rustymail.kern.Bilderstand
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import org.junit.Assert.assertEquals
import org.junit.Test

/** Was die Blätter eines Gesprächs vom Kern bekommen. */
class MailbilderTest {
    private val freigaben = mutableSetOf<String>()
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

            /** n1 kommt wirklich vom Shop, n2 gibt sich nur dafür aus. */
            override suspend fun bilderstand(nachrichtIds: List<String>) =
                nachrichtIds.map {
                    val freigabe =
                        when {
                            "shop@beispiel.de" !in freigaben -> Bilderfreigabe.KEINE
                            it == "n1" -> Bilderfreigabe.SOFORT
                            else -> Bilderfreigabe.NICHT_BESTAETIGT
                        }
                    Bilderstand(it, "shop@beispiel.de", freigabe)
                }

            override suspend fun bilderfreigabeSetzen(absender: String) {
                if (absender.isEmpty()) throw Fehler.Eingabe("keine Adresse")
                freigaben += absender
            }

            override suspend fun bilderfreigabeEntfernen(absender: String) {
                freigaben -= absender
            }
        }

    private val gemeldet = mutableListOf<String>()
    private val bilder = Mailbilder(quelle(kern), CoroutineScope(UnconfinedTestDispatcher())) { gemeldet += it }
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

    /** Ob die Freigabe für eine Nachricht gilt, sagt der Kern: Die Fälschung bleibt ohne Bilder. */
    @Test
    fun ein_freigegebener_absender_laedt_sofort_die_faelschung_nicht() =
        runBlocking {
            bilder.nachsehen(listOf("n1", "n2"))
            assertEquals(403, bilder.anfrage("n1", pixel).status)

            bilder.freigeben("shop@beispiel.de", immer = true)
            assertEquals(200, bilder.anfrage("n1", pixel).status)
            assertEquals(403, bilder.anfrage("n2", pixel).status)

            bilder.freigeben("shop@beispiel.de", immer = false)
            assertEquals(403, bilder.anfrage("n1", pixel).status)
            assertEquals(listOf(pixel), geholt)
        }

    /** Was jemand selbst angetippt hat, bleibt — auch wenn danach neu gefragt wird. */
    @Test
    fun angetippte_bilder_ueberstehen_das_nachsehen_und_ein_fehler_wird_gemeldet() =
        runBlocking {
            bilder.erlauben("n2")
            bilder.nachsehen(listOf("n1", "n2"))
            assertEquals(setOf("n2"), bilder.erlaubt.value)

            bilder.freigeben("", immer = true)
            assertEquals(1, gemeldet.size)
        }

    @Test
    fun inline_bilder_kommen_aus_der_eigenen_nachricht_und_ein_fehler_ist_eine_ablehnung() {
        assertEquals(200, bilder.anfrage("n2", "https://cid.rustymail.invalid/logo").status)
        assertEquals(403, bilder.anfrage("n2", "https://cid.rustymail.invalid/fehlt").status)
        assertEquals(listOf("n2 cid:logo", "n2 cid:fehlt"), geholt)
    }
}
