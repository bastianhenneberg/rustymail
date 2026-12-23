@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.schreiben

import de.rustymail.app.Hauptthread
import de.rustymail.app.SchreibhilfeAttrappe
import de.rustymail.app.absatz
import de.rustymail.app.lauf
import de.rustymail.app.navigation.Schreibauftrag
import de.rustymail.app.quelle
import de.rustymail.app.schreiben.editor.Formtext
import de.rustymail.app.schreiben.editor.Zeichenform
import de.rustymail.app.unbenutzterKern
import de.rustymail.kern.Adresse
import de.rustymail.kern.AnhangAnsicht
import de.rustymail.kern.Bild
import de.rustymail.kern.Datei
import de.rustymail.kern.Entwurf
import de.rustymail.kern.Entwurfsinhalt
import de.rustymail.kern.Fehler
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
            dokument = Schreibdokument(bloecke = listOf(absatz("Passt Donnerstag?"))),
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

    /**
     * Das Konto schreibt formatiert (#11455). Die Tests der Kopffelder und
     * des Sicherns laufen über „Nur Text“, die des Editors setzen es.
     */
    private var formatiert = false
    private val abgelegt = mutableListOf<String>()
    private val hilfe = SchreibhilfeAttrappe()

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
                formatiert = formatiert,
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

            override suspend fun entwurfBilderAblegen(
                entwurfId: String,
                bilder: List<Bild>,
            ) {
                ablauf += "bilder $entwurfId"
                abgelegt += bilder.map { it.dateiname }
            }

            override suspend fun entwurfOeffnen(
                ordnerId: String,
                schluessel: String,
            ) = Entwurf(
                id = "e7",
                stand = 3,
                inhalt = gespeichert!!,
                anhaenge = emptyList(),
                bilder = listOf(Bild("bild.logo.png@rustymail", "logo.png", "image/png", byteArrayOf(1))),
                verliertFormatierung = false,
                versandUnklarSeit = null,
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

            override suspend fun entwurfAnhaengen(
                entwurfId: String,
                dateien: List<Datei>,
            ): List<AnhangAnsicht> {
                ablauf += "anhaengen $entwurfId ${dateien.joinToString { it.dateiname }}"
                if (dateien.sumOf { it.inhalt.size } > GRENZE) throw Fehler.Eingabe("Die Anhänge sind zu groß.")
                anhaenge += dateien.mapIndexed { i, d -> anhangAnsicht("$entwurfId/${anhaenge.size + i}", d.dateiname) }
                return anhaenge.toList()
            }

            override suspend fun entwurfAnhangEntfernen(
                entwurfId: String,
                anhangId: String,
            ): List<AnhangAnsicht> {
                anhaenge.removeAll { it.id == anhangId }
                return anhaenge.toList()
            }
        }

    private val anhaenge = mutableListOf<AnhangAnsicht>()

    private fun anhangAnsicht(
        id: String,
        name: String,
    ) = AnhangAnsicht(id, name, "application/pdf", 3u, inline = false, contentId = null)

    /** The core attaches only to a saved draft: a new mail is saved first, even empty. */
    @Test
    fun attaching_saves_the_draft_first() =
        runTest(haupt.dispatcher) {
            val schreiben = neu()
            schreiben.attach(listOf(Datei("plan.pdf", "application/pdf", byteArrayOf(1, 2, 3))))
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("speichern e1 1", "anhaengen e1 plan.pdf"), ablauf)
            assertEquals(
                listOf("plan.pdf"),
                schreiben.zustand.value.attachments
                    .map { it.dateiname },
            )

            schreiben.removeAttachment("e1/0")
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<AnhangAnsicht>(), schreiben.zustand.value.attachments)
        }

    /** Over the limit nothing is attached, and the core's sentence says why. */
    @Test
    fun too_much_is_the_cores_sentence() =
        runTest(haupt.dispatcher) {
            val schreiben = neu()
            schreiben.attach(listOf(Datei("film.mp4", "video/mp4", ByteArray(GRENZE + 1))))
            testScheduler.advanceUntilIdle()
            assertEquals("Die Anhänge sind zu groß.", schreiben.zustand.value.meldung)
            assertEquals(emptyList<AnhangAnsicht>(), schreiben.zustand.value.attachments)
        }

    /** Counter-check: an empty pick does nothing, not even a save. */
    @Test
    fun nothing_picked_changes_nothing() =
        runTest(haupt.dispatcher) {
            neu().attach(emptyList())
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<String>(), ablauf)
        }

    private fun TestScope.antwort(): SchreibenViewModel {
        val auftrag = Schreibauftrag.Vorlage("k1", Schreibart.ANTWORTEN, "n1")
        val schreiben = SchreibenViewModel(quelle(kern), auftrag, backgroundScope, hilfe)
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
            val schreiben = SchreibenViewModel(quelle(kern), auftrag, backgroundScope, hilfe)
            testScheduler.advanceUntilIdle()
            schreiben.aendern { it.copy(text = "") }
            schreiben.senden()
            testScheduler.advanceUntilIdle()
            assertEquals("Die Nachricht ist leer.", schreiben.zustand.value.meldung)
            assertFalse(ablauf.any { it.startsWith("senden") })
        }

    private fun TestScope.neu(): SchreibenViewModel {
        val schreiben =
            SchreibenViewModel(quelle(kern), Schreibauftrag.Vorlage("k1", Schreibart.NEU), backgroundScope, hilfe)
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

    // --- Formatiert (#11455) ------------------------------------------------

    /** Eine formatierte Antwort beginnt mit dem Original als Zitat im Editor, nicht im Textfeld. */
    @Test
    fun eine_formatierte_antwort_zitiert_im_editor() =
        runTest(haupt.dispatcher) {
            formatiert = true
            val stand = antwort().zustand.value
            val dokument = stand.editor!!.dokument()
            val zitiert = dokument.bloecke.last()
            assertEquals(1u, zitiert.zitat)
            assertEquals(listOf(lauf("Passt Donnerstag?")), zitiert.laeufe)
            assertTrue(
                "die Einleitung steht über dem Zitat",
                dokument.bloecke.any { b ->
                    b.laeufe.any { it.text.startsWith("Am 15.12.2026") || it.text.startsWith("Am ") }
                },
            )
        }

    /** Gespeichert wird das Dokument samt Textfassung, die Bilder gehen danach zum Entwurf. */
    @Test
    fun formatiert_gesichert_wird_das_dokument_und_seine_bilder() =
        runTest(haupt.dispatcher) {
            formatiert = true
            val schreiben = antwort()
            val editor = schreiben.zustand.value.editor!!
            editor.anwenden { von, bis ->
                einsetzen(von, bis, Formtext("Ja", listOf(Zeichenform(fett = true), Zeichenform(fett = true))))
            }
            schreiben.bildEinfuegen(Datei("logo.png", "image/png", byteArrayOf(1, 2)))
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("speichern e1 1", "bilder e1"), ablauf)
            assertEquals(listOf("logo.png"), abgelegt)
            val inhalt = gespeichert!!
            val erster = inhalt.dokument!!.bloecke.first()
            assertEquals(lauf("Ja").copy(fett = true), erster.laeufe[0])
            assertEquals("bild.logo.png@rustymail", erster.laeufe[1].bild?.contentId)
            assertTrue("die Textfassung kommt mit", inhalt.text.startsWith("Ja"))

            // Ein zweites Sichern legt dasselbe Bild nicht noch einmal ab.
            editor.anwenden { von, bis -> einsetzen(von, bis, Formtext("!")) }
            schreiben.senden()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("speichern e1 1", "bilder e1", "speichern e1 2", "senden e1"), ablauf)
        }

    /** Nach „Nur Text“ geht Formatierung verloren: erst fragen, dann umschalten. Zurück geht ohne Frage. */
    @Test
    fun umschalten_auf_nur_text_fragt_erst() =
        runTest(haupt.dispatcher) {
            formatiert = true
            val schreiben = neu()
            val editor = schreiben.zustand.value.editor!!
            editor.anwenden { von, bis ->
                einsetzen(von, bis, Formtext("Hallo", List(5) { Zeichenform(kursiv = true) }))
            }
            schreiben.schreibweiseWaehlen(false)
            assertTrue(schreiben.zustand.value.nurTextFragen)
            assertTrue("noch formatiert", schreiben.zustand.value.editor != null)
            schreiben.nurTextAntworten(false)
            assertFalse(schreiben.zustand.value.nurTextFragen)
            assertTrue("abgebrochen: bleibt formatiert", schreiben.zustand.value.editor != null)
            schreiben.schreibweiseWaehlen(false)
            schreiben.nurTextAntworten(true)
            var stand = schreiben.zustand.value
            assertEquals(null, stand.editor)
            assertTrue(stand.inhalt!!.text.startsWith("Hallo"))
            testScheduler.advanceUntilIdle()
            assertEquals(null, gespeichert!!.dokument)

            schreiben.schreibweiseWaehlen(true)
            stand = schreiben.zustand.value
            assertFalse(stand.nurTextFragen)
            assertEquals(
                listOf(lauf("Hallo")),
                stand.editor!!
                    .dokument()
                    .bloecke
                    .first()
                    .laeufe,
            )
        }

    /** Ohne Formatierung im Text geht „Nur Text“ ohne Frage. */
    @Test
    fun ohne_formatierung_wird_nicht_gefragt() =
        runTest(haupt.dispatcher) {
            formatiert = true
            val schreiben = neu()
            schreiben.zustand.value.editor!!
                .anwenden { von, bis -> einsetzen(von, bis, Formtext("Hallo")) }
            schreiben.schreibweiseWaehlen(false)
            assertFalse(schreiben.zustand.value.nurTextFragen)
            assertEquals(null, schreiben.zustand.value.editor)
        }

    /** HTML aus der Zwischenablage geht durch den Kern; was er entfernt, sagt er. */
    @Test
    fun eingefuegtes_html_wird_bereinigt_und_gemeldet() =
        runTest(haupt.dispatcher) {
            formatiert = true
            val schreiben = neu()
            schreiben.htmlEinfuegen("<p><b>fett</b> und normal</p><script>x()</script>")
            val stand = schreiben.zustand.value
            assertEquals("Beim Bereinigen entfernt: Skripte.", stand.meldung)
            assertEquals(
                listOf(lauf("fett").copy(fett = true), lauf(" und normal")),
                stand.editor!!
                    .dokument()
                    .bloecke
                    .first()
                    .laeufe,
            )
        }

    /** Ein formatierter Entwurf öffnet wieder formatiert, mit seinen Bildern — und ohne sie erneut abzulegen. */
    @Test
    fun ein_formatierter_entwurf_oeffnet_formatiert() =
        runTest(haupt.dispatcher) {
            formatiert = true
            val erst = antwort()
            erst.zustand.value.editor!!.bildEinfuegen(
                hilfe.bildVorbereiten(Datei("logo.png", "image/png", byteArrayOf(1))),
            )
            testScheduler.advanceUntilIdle()
            val vorher = gespeichert!!.dokument!!
            ablauf.clear()
            val weiter = SchreibenViewModel(quelle(kern), Schreibauftrag.Entwurf("o1", "s1"), backgroundScope, hilfe)
            testScheduler.advanceUntilIdle()
            val stand = weiter.zustand.value
            assertTrue(stand.fortgesetzt)
            assertEquals(vorher, stand.editor!!.dokument())
            assertEquals(null, stand.inhalt!!.dokument)
            assertTrue("das Bild ist da", stand.editor.bild("bild.logo.png@rustymail") != null)
            stand.editor.anwenden { von, bis -> einsetzen(von, bis, Formtext("x")) }
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("speichern e7 4"), ablauf)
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

private const val GRENZE = 16
