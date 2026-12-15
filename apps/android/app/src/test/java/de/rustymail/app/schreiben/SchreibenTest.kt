@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.schreiben

import de.rustymail.app.Hauptthread
import de.rustymail.app.navigation.Schreibauftrag
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.kern.Adresse
import de.rustymail.kern.AnhangAnsicht
import de.rustymail.kern.Entwurfsinhalt
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Schreibart
import de.rustymail.kern.Schreibdokument
import de.rustymail.kern.Schreibvorlage
import de.rustymail.kern.Signatur
import de.rustymail.kern.Signaturart
import de.rustymail.kern.Zitat
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import java.time.ZoneOffset

class SchreibenTest {
    @get:Rule val haupt = Hauptthread()

    private val zitat =
        Zitat(
            von = Adresse("Sommer, Lena", "lena@localhost"),
            an = listOf(Adresse(null, "abgleich@localhost")),
            kopie = emptyList(),
            betreff = "Treffen",
            // 15.12.2026, 10:00 UTC
            gesendetAm = 1_797_328_800_000L,
            text = "> Passt Donnerstag?",
            dokument = Schreibdokument(bloecke = emptyList()),
        )

    @Test
    fun die_einleitung_einer_antwort_nennt_datum_und_absender() {
        assertEquals(
            zeilen("""Am 15.12.2026 um 10:00 schrieb "Sommer, Lena" <lena@localhost>:""", "> Passt Donnerstag?"),
            zitatEinleiten(Schreibart.ANTWORTEN, zitat, ZoneOffset.UTC),
        )
    }

    @Test
    fun eine_weiterleitung_bekommt_den_kopf_der_nachricht() {
        val text = zitatEinleiten(Schreibart.WEITERLEITEN, zitat, ZoneOffset.UTC)
        val kopf =
            zeilen("---------- Weitergeleitete Nachricht ----------", """Von: "Sommer, Lena" <lena@localhost>""", "")
        assertTrue(text.startsWith(kopf))
        assertTrue(text.contains(zeilen("", "Betreff: Treffen", "An: abgleich@localhost", "", "> Passt Donnerstag?")))
    }

    @Test
    fun oben_ist_platz_darunter_signatur_dann_zitat() {
        assertEquals(zeilen("", "", "-- ", "Lena", "", "Zitat"), vorbelegung(zeilen("-- ", "Lena"), "Zitat"))
        assertEquals("", vorbelegung(null, null))
        assertTrue(ohneEigenenText(Schreibart.NEU, zeilen("", "", "-- ", "Lena")))
        assertFalse(ohneEigenenText(Schreibart.ANTWORTEN, zeilen("", "", "Am … schrieb")))
    }

    /** Was die Attrappe erlebt, in der Reihenfolge. */
    private val ablauf = mutableListOf<String>()
    private var gespeichert: Entwurfsinhalt? = null

    /** Das Konto hat eine HTML-Signatur (#11448). */
    private var mitHtml = false

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override suspend fun schreibvorlage(
                kontoId: String,
                art: Schreibart,
                bezugNachrichtId: String?,
            ) = Schreibvorlage(
                kontoId = kontoId,
                art = art,
                entwurfId = "e1",
                // Wie im Kern: Eine HTML-Signatur steht nicht im Text.
                signatur = if (mitHtml) null else "-- \nAbgleich",
                htmlSignatur = mitHtml,
                formatiert = true,
                bezugNachrichtId = bezugNachrichtId,
                // Wie im Kern: Eine neue Mail beginnt leer.
                an = if (art == Schreibart.NEU) emptyList() else listOf(zitat.von),
                kopie = emptyList(),
                betreff = if (art == Schreibart.NEU) "" else "Re: Treffen",
                zitat = zitat.takeIf { art != Schreibart.NEU },
                anhaenge = emptyList(),
            )

            override suspend fun entwurfSpeichern(
                entwurfId: String,
                stand: Long,
                inhalt: Entwurfsinhalt,
            ): List<AnhangAnsicht> {
                ablauf += "speichern $entwurfId $stand"
                gespeichert = inhalt
                return emptyList()
            }

            override suspend fun signatur(kontoId: String) =
                Signatur(
                    art = Signaturart.HTML,
                    text = null,
                    html = "<p>Lena</p>",
                    bilder = emptyList(),
                    textfassung = "Lena",
                    fremdeBilder = 0u,
                    hinweise = emptyList(),
                )

            override suspend fun entwurfSenden(entwurfId: String) {
                ablauf += "senden $entwurfId"
            }

            override suspend fun entwurfVerwerfen(entwurfId: String) {
                ablauf += "verwerfen $entwurfId"
            }

            override suspend fun entwuerfeAbgleichen(kontoId: String) {
                ablauf += "abgleichen $kontoId"
            }
        }

    private fun TestScope.antwort(): SchreibenViewModel {
        val auftrag = Schreibauftrag.Vorlage("k1", Schreibart.ANTWORTEN, "n1")
        val schreiben = SchreibenViewModel(quelle(kern), auftrag, backgroundScope)
        testScheduler.advanceUntilIdle()
        return schreiben
    }

    @Test
    fun die_antwort_ist_vorbelegt_und_noch_kein_entwurf() =
        runTest(haupt.dispatcher) {
            val inhalt = antwort().zustand.value.inhalt!!
            assertEquals("\"Sommer, Lena\" <lena@localhost>", inhalt.an)
            assertEquals("Re: Treffen", inhalt.betreff)
            assertTrue(inhalt.text.startsWith(zeilen("", "", "-- ", "Abgleich", "", "Am ")))
            assertEquals("n1", inhalt.bezugNachrichtId)
            assertEquals(emptyList<String>(), ablauf)
        }

    @Test
    fun eine_html_signatur_steht_unter_dem_text_und_laesst_sich_abschalten() =
        runTest(haupt.dispatcher) {
            mitHtml = true
            val schreiben = antwort()
            val stand = schreiben.zustand.value
            assertEquals("<p>Lena</p>", stand.signatur?.html)
            val inhalt = stand.inhalt!!
            assertTrue(inhalt.mitSignatur)
            assertFalse("nicht auch im Text", inhalt.text.contains("-- \n"))
            schreiben.aendern { it.copy(text = "Passt." + it.text, mitSignatur = false) }
            testScheduler.advanceUntilIdle()
            assertEquals(false, gespeichert?.mitSignatur)
        }

    @Test
    fun nach_einer_tipppause_wird_gesichert_und_gesendet_wird_der_gesicherte_stand() =
        runTest(haupt.dispatcher) {
            val schreiben = antwort()
            schreiben.aendern { it.copy(text = "Passt." + it.text) }
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("speichern e1 1"), ablauf)
            schreiben.aendern { it.copy(text = "Passt gut." + it.text.removePrefix("Passt.")) }
            schreiben.senden()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("speichern e1 1", "speichern e1 2", "senden e1"), ablauf)
            assertTrue(gespeichert!!.text.startsWith("Passt gut."))
            assertTrue(schreiben.zustand.value.fertig)
        }

    @Test
    fun eine_leere_nachricht_geht_nicht_raus() =
        runTest(haupt.dispatcher) {
            val auftrag = Schreibauftrag.Vorlage("k1", Schreibart.NEU)
            val schreiben = SchreibenViewModel(quelle(kern), auftrag, backgroundScope)
            testScheduler.advanceUntilIdle()
            schreiben.aendern { it.copy(text = "") }
            schreiben.senden()
            testScheduler.advanceUntilIdle()
            assertEquals("Die Nachricht ist leer.", schreiben.zustand.value.meldung)
            assertFalse(ablauf.any { it.startsWith("senden") })
        }

    private fun TestScope.neu(): SchreibenViewModel {
        val schreiben = SchreibenViewModel(quelle(kern), Schreibauftrag.Vorlage("k1", Schreibart.NEU), backgroundScope)
        testScheduler.advanceUntilIdle()
        return schreiben
    }

    /** Bug #1859: Ein Betreff allein ist schon ein Entwurf. */
    @Test
    fun ein_betreff_allein_wird_gesichert() =
        runTest(haupt.dispatcher) {
            val schreiben = neu()
            schreiben.aendern { it.copy(betreff = "Treffen") }
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("speichern e1 1"), ablauf)
            assertEquals("Treffen", gespeichert!!.betreff)
        }

    /** Gegenprobe zu #1859: Wer nur Leerraum tippt, hat nichts geschrieben — die Signatur zählt nicht. */
    @Test
    fun eine_neue_mail_nur_mit_signatur_bleibt_ungesichert() =
        runTest(haupt.dispatcher) {
            val schreiben = neu()
            schreiben.aendern { it.copy(betreff = " ", text = " " + it.text) }
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<String>(), ablauf)
        }

    @Test
    fun verworfen_geht_auch_die_serverkopie_gleich_weg() =
        runTest(haupt.dispatcher) {
            val schreiben = antwort()
            schreiben.aendern { it.copy(text = "Doch nicht." + it.text) }
            testScheduler.advanceUntilIdle()
            schreiben.verwerfen()
            testScheduler.advanceUntilIdle()
            // Das Abgleichen läuft in `nachher` (hier backgroundScope), das
            // advanceUntilIdle nicht abwartet.
            testScheduler.runCurrent()
            assertEquals(listOf("speichern e1 1", "verwerfen e1", "abgleichen k1"), ablauf)
            assertTrue(schreiben.zustand.value.fertig)
        }

    @Test
    fun ein_fortgesetzter_entwurf_heisst_nach_seinem_betreff() {
        assertEquals("Neue Nachricht", titel(Schreibart.NEU, fortgesetzt = false, betreff = "Treffen"))
        assertEquals("Antworten", titel(Schreibart.ANTWORTEN, fortgesetzt = false, betreff = "Re: Treffen"))
        assertEquals("Treffen", titel(Schreibart.NEU, fortgesetzt = true, betreff = " Treffen "))
        assertEquals("Re: Treffen", titel(Schreibart.ANTWORTEN, fortgesetzt = true, betreff = "Re: Treffen"))
        assertEquals("Entwurf", titel(Schreibart.NEU, fortgesetzt = true, betreff = ""))
        assertEquals("Entwurf", titel(null, fortgesetzt = true, betreff = null))
    }
}

/** Mehrzeiliger Text Zeile für Zeile: lesbarer als Ketten aus \n. */
private fun zeilen(vararg zeile: String) = zeile.joinToString("\n")
