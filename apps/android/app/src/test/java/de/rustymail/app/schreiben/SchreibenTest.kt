@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.schreiben

import de.rustymail.app.Hauptthread
import de.rustymail.app.SchreibhilfeAttrappe
import de.rustymail.app.XmlTexts
import de.rustymail.app.absatz
import de.rustymail.app.lauf
import de.rustymail.app.lesen.SuggestedReply
import de.rustymail.app.navigation.Schreibauftrag
import de.rustymail.app.quelle
import de.rustymail.app.schreiben.editor.Formtext
import de.rustymail.app.schreiben.editor.Zeichenform
import de.rustymail.app.unbenutzterKern
import de.rustymail.core.Address
import de.rustymail.core.AttachmentInfo
import de.rustymail.core.ComposeDocument
import de.rustymail.core.ComposeImage
import de.rustymail.core.ComposeKind
import de.rustymail.core.ComposeTemplate
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import de.rustymail.core.Draft
import de.rustymail.core.DraftContent
import de.rustymail.core.DraftFile
import de.rustymail.core.Quote
import de.rustymail.core.Signature
import de.rustymail.core.SignatureKind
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
        Quote(
            from = Address("Sommer, Lena", "lena@localhost"),
            to = listOf(Address(null, "abgleich@localhost")),
            cc = emptyList(),
            subject = "Treffen",
            // 15.12.2026, 10:00 UTC
            sentAt = 1_797_328_800_000L,
            text = "> Passt Donnerstag?",
            document = ComposeDocument(blocks = listOf(absatz("Passt Donnerstag?"))),
        )

    @Test
    fun die_einleitung_einer_antwort_nennt_datum_und_absender() {
        assertEquals(
            zeilen("""Am 15.12.2026 um 10:00 schrieb "Sommer, Lena" <lena@localhost>:""", "> Passt Donnerstag?"),
            zitatEinleiten(XmlTexts.GERMAN, ComposeKind.REPLY, zitat, ZoneOffset.UTC),
        )
    }

    @Test
    fun eine_weiterleitung_bekommt_den_kopf_der_nachricht() {
        val text = zitatEinleiten(XmlTexts.GERMAN, ComposeKind.FORWARD, zitat, ZoneOffset.UTC)
        val kopf =
            zeilen("---------- Weitergeleitete Nachricht ----------", """Von: "Sommer, Lena" <lena@localhost>""", "")
        assertTrue(text.startsWith(kopf))
        assertTrue(text.contains(zeilen("", "Betreff: Treffen", "An: abgleich@localhost", "", "> Passt Donnerstag?")))
    }

    @Test
    fun in_english_the_headers_are_english() {
        assertEquals(
            zeilen("""On 15 Dec 2026 at 10:00, "Sommer, Lena" <lena@localhost> wrote:""", "> Passt Donnerstag?"),
            zitatEinleiten(XmlTexts.ENGLISH, ComposeKind.REPLY, zitat, ZoneOffset.UTC),
        )
        val text = zitatEinleiten(XmlTexts.ENGLISH, ComposeKind.FORWARD, zitat, ZoneOffset.UTC)
        val kopf = zeilen("---------- Forwarded message ----------", """From: "Sommer, Lena" <lena@localhost>""", "")
        assertTrue(text.startsWith(kopf))
        assertTrue(text.contains(zeilen("", "Subject: Treffen", "To: abgleich@localhost", "", "> Passt Donnerstag?")))
        assertEquals("New message", titel(XmlTexts.ENGLISH, ComposeKind.NEW, fortgesetzt = false, betreff = null))
    }

    @Test
    fun oben_ist_platz_darunter_signatur_dann_zitat() {
        assertEquals(zeilen("", "", "-- ", "Lena", "", "Zitat"), vorbelegung(zeilen("-- ", "Lena"), "Zitat"))
        assertEquals("", vorbelegung(null, null))
        assertTrue(ohneEigenenText(ComposeKind.NEW, zeilen("", "", "-- ", "Lena")))
        assertFalse(ohneEigenenText(ComposeKind.REPLY, zeilen("", "", "Am … schrieb")))
    }

    /** Was die Attrappe erlebt, in der Reihenfolge. */
    private val ablauf = mutableListOf<String>()
    private var gespeichert: DraftContent? = null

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
        object : CoreInterface by unbenutzterKern() {
            override suspend fun composeTemplate(
                accountId: String,
                kind: ComposeKind,
                referenceLocalId: String?,
            ) = ComposeTemplate(
                accountId = accountId,
                kind = kind,
                draftId = "e1",
                // Wie im Kern: Eine HTML-Signatur steht nicht im Text.
                signature = if (mitHtml) null else "-- \nAbgleich",
                htmlSignature = mitHtml,
                formatted = formatiert,
                referenceLocalId = referenceLocalId,
                // Wie im Kern: Eine neue Mail beginnt leer.
                to = if (kind == ComposeKind.NEW) emptyList() else listOf(zitat.from),
                cc = emptyList(),
                subject = if (kind == ComposeKind.NEW) "" else "Re: Treffen",
                quote = zitat.takeIf { kind != ComposeKind.NEW },
                attachments = emptyList(),
            )

            override suspend fun saveDraft(
                draftId: String,
                state: Long,
                content: DraftContent,
            ): List<AttachmentInfo> {
                ablauf += "speichern $draftId $state"
                gespeichert = content
                return emptyList()
            }

            override suspend fun signature(accountId: String) =
                Signature(
                    kind = SignatureKind.HTML,
                    text = null,
                    html = "<p>Lena</p>",
                    images = emptyList(),
                    textVersion = "Lena",
                    remoteImages = 0u,
                    hints = emptyList(),
                )

            override suspend fun saveDraftImages(
                draftId: String,
                images: List<ComposeImage>,
            ) {
                ablauf += "bilder $draftId"
                abgelegt += images.map { it.fileName }
            }

            override suspend fun openDraft(
                folderId: String,
                key: String,
            ) = Draft(
                id = "e7",
                state = 3,
                content = gespeichert!!,
                attachments = emptyList(),
                images = listOf(ComposeImage("bild.logo.png@rustymail", "logo.png", "image/png", byteArrayOf(1))),
                losesFormatting = false,
                sendingUnclearSince = null,
            )

            override suspend fun sendDraft(draftId: String) {
                ablauf += "senden $draftId"
            }

            override suspend fun discardDraft(draftId: String) {
                ablauf += "verwerfen $draftId"
            }

            override suspend fun syncDrafts(accountId: String) {
                ablauf += "abgleichen $accountId"
            }

            override suspend fun attachToDraft(
                draftId: String,
                files: List<DraftFile>,
            ): List<AttachmentInfo> {
                ablauf += "anhaengen $draftId ${files.joinToString { it.fileName }}"
                if (files.sumOf { it.content.size } >
                    GRENZE
                ) {
                    throw CoreException.InvalidInput("Die Anhänge sind zu groß.")
                }
                anhaenge += files.mapIndexed { i, d -> anhangAnsicht("$draftId/${anhaenge.size + i}", d.fileName) }
                return anhaenge.toList()
            }

            override suspend fun removeDraftAttachment(
                draftId: String,
                attachmentId: String,
            ): List<AttachmentInfo> {
                anhaenge.removeAll { it.id == attachmentId }
                return anhaenge.toList()
            }
        }

    private val anhaenge = mutableListOf<AttachmentInfo>()

    private fun anhangAnsicht(
        id: String,
        name: String,
    ) = AttachmentInfo(id, name, "application/pdf", 3u, inline = false, contentId = null)

    /** The core attaches only to a saved draft: a new mail is saved first, even empty. */
    @Test
    fun attaching_saves_the_draft_first() =
        runTest(haupt.dispatcher) {
            val schreiben = neu()
            schreiben.attach(listOf(DraftFile("plan.pdf", "application/pdf", byteArrayOf(1, 2, 3))))
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("speichern e1 1", "anhaengen e1 plan.pdf"), ablauf)
            assertEquals(
                listOf("plan.pdf"),
                schreiben.zustand.value.attachments
                    .map { it.fileName },
            )

            schreiben.removeAttachment("e1/0")
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<AttachmentInfo>(), schreiben.zustand.value.attachments)
        }

    /** Over the limit nothing is attached, and the core's sentence says why. */
    @Test
    fun too_much_is_the_cores_sentence() =
        runTest(haupt.dispatcher) {
            val schreiben = neu()
            schreiben.attach(listOf(DraftFile("film.mp4", "video/mp4", ByteArray(GRENZE + 1))))
            testScheduler.advanceUntilIdle()
            assertEquals("Die Anhänge sind zu groß.", schreiben.zustand.value.meldung)
            assertEquals(emptyList<AttachmentInfo>(), schreiben.zustand.value.attachments)
        }

    /** Counter-check: an empty pick does nothing, not even a save. */
    @Test
    fun nothing_picked_changes_nothing() =
        runTest(haupt.dispatcher) {
            neu().attach(emptyList())
            testScheduler.advanceUntilIdle()
            assertEquals(emptyList<String>(), ablauf)
        }

    /** A suggestion stands above signature and quote, is saved as a draft and can be undone. Nothing is sent. */
    @Test
    fun a_suggested_reply_becomes_a_draft_and_nothing_is_sent() =
        runTest(haupt.dispatcher) {
            for (rich in listOf(true, false)) {
                formatiert = rich
                ablauf.clear()
                val auftrag = Schreibauftrag.Vorlage("k1", ComposeKind.REPLY, "n1")
                val reply = SuggestedReply(zeilen("Hallo Lena,", "gern am [Datum]."), "von Claude")
                val schreiben =
                    SchreibenViewModel(quelle(kern), auftrag, backgroundScope, XmlTexts.GERMAN, hilfe, reply)
                testScheduler.advanceUntilIdle()
                assertEquals("von Claude", schreiben.zustand.value.suggestedBy)
                val text = gespeichert!!.text
                assertTrue(text, text.startsWith(zeilen("Hallo Lena,", "gern am [Datum].", "", "-- ", "Abgleich")))
                assertEquals(listOf("speichern e1 1"), ablauf)
                val editor = schreiben.zustand.value.editor
                if (editor != null) {
                    assertEquals(listOf("[Datum]"), editor.gapNames)
                    editor.rueckgaengig()
                    assertFalse(hilfe.alsText(editor.dokument()).contains("Hallo"))
                    testScheduler.advanceUntilIdle()
                } else {
                    assertEquals(1, schreiben.zustand.value.plainGaps.size)
                }
            }
        }

    /** An adopted revision goes back in one step, in the editor and in „Nur Text“. */
    @Test
    fun an_adopted_revision_can_be_undone() =
        runTest(haupt.dispatcher) {
            for (rich in listOf(true, false)) {
                formatiert = rich
                val schreiben = antwort()
                val before = schreiben.draft.document()
                val blocks = listOf(absatz("Neu")) + before.blocks.drop(1)
                schreiben.draft.replace(ComposeDocument(blocks))
                assertEquals(blocks, schreiben.draft.document().blocks)
                assertTrue(schreiben.zustand.value.revision != null)
                schreiben.undoRevision()
                assertEquals(before, schreiben.draft.document())
                assertEquals(null, schreiben.zustand.value.revision)
            }
        }

    private fun TestScope.antwort(): SchreibenViewModel {
        val auftrag = Schreibauftrag.Vorlage("k1", ComposeKind.REPLY, "n1")
        val schreiben = SchreibenViewModel(quelle(kern), auftrag, backgroundScope, XmlTexts.GERMAN, hilfe)
        testScheduler.advanceUntilIdle()
        return schreiben
    }

    @Test
    fun die_antwort_ist_vorbelegt_und_noch_kein_entwurf() =
        runTest(haupt.dispatcher) {
            val inhalt = antwort().zustand.value.inhalt!!
            assertEquals("\"Sommer, Lena\" <lena@localhost>", inhalt.to)
            assertEquals("Re: Treffen", inhalt.subject)
            assertTrue(inhalt.text.startsWith(zeilen("", "", "-- ", "Abgleich", "", "Am ")))
            assertEquals("n1", inhalt.referenceLocalId)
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
            assertTrue(inhalt.withSignature)
            assertFalse("nicht auch im Text", inhalt.text.contains("-- \n"))
            schreiben.aendern { it.copy(text = "Passt." + it.text, withSignature = false) }
            testScheduler.advanceUntilIdle()
            assertEquals(false, gespeichert?.withSignature)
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
            val auftrag = Schreibauftrag.Vorlage("k1", ComposeKind.NEW)
            val schreiben = SchreibenViewModel(quelle(kern), auftrag, backgroundScope, XmlTexts.GERMAN, hilfe)
            testScheduler.advanceUntilIdle()
            schreiben.aendern { it.copy(text = "") }
            schreiben.senden()
            testScheduler.advanceUntilIdle()
            assertEquals("Die Nachricht ist leer.", schreiben.zustand.value.meldung)
            assertFalse(ablauf.any { it.startsWith("senden") })
        }

    private fun TestScope.neu(): SchreibenViewModel {
        val schreiben =
            SchreibenViewModel(
                quelle(kern),
                Schreibauftrag.Vorlage("k1", ComposeKind.NEW),
                backgroundScope,
                XmlTexts.GERMAN,
                hilfe,
            )
        testScheduler.advanceUntilIdle()
        return schreiben
    }

    /** Bug #1859: Ein Betreff allein ist schon ein Entwurf. */
    @Test
    fun ein_betreff_allein_wird_gesichert() =
        runTest(haupt.dispatcher) {
            val schreiben = neu()
            schreiben.aendern { it.copy(subject = "Treffen") }
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("speichern e1 1"), ablauf)
            assertEquals("Treffen", gespeichert!!.subject)
        }

    /** Gegenprobe zu #1859: Wer nur Leerraum tippt, hat nichts geschrieben — die Signatur zählt nicht. */
    @Test
    fun eine_neue_mail_nur_mit_signatur_bleibt_ungesichert() =
        runTest(haupt.dispatcher) {
            val schreiben = neu()
            schreiben.aendern { it.copy(subject = " ", text = " " + it.text) }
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
            val zitiert = dokument.blocks.last()
            assertEquals(1u, zitiert.quote)
            assertEquals(listOf(lauf("Passt Donnerstag?")), zitiert.runs)
            assertTrue(
                "die Einleitung steht über dem Zitat",
                dokument.blocks.any { b ->
                    b.runs.any { it.text.startsWith("Am 15.12.2026") || it.text.startsWith("Am ") }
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
            schreiben.bildEinfuegen(DraftFile("logo.png", "image/png", byteArrayOf(1, 2)))
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("speichern e1 1", "bilder e1"), ablauf)
            assertEquals(listOf("logo.png"), abgelegt)
            val inhalt = gespeichert!!
            val erster = inhalt.document!!.blocks.first()
            assertEquals(lauf("Ja").copy(bold = true), erster.runs[0])
            assertEquals("bild.logo.png@rustymail", erster.runs[1].image?.contentId)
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
            assertEquals(null, gespeichert!!.document)

            schreiben.schreibweiseWaehlen(true)
            stand = schreiben.zustand.value
            assertFalse(stand.nurTextFragen)
            assertEquals(
                listOf(lauf("Hallo")),
                stand.editor!!
                    .dokument()
                    .blocks
                    .first()
                    .runs,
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
                listOf(lauf("fett").copy(bold = true), lauf(" und normal")),
                stand.editor!!
                    .dokument()
                    .blocks
                    .first()
                    .runs,
            )
        }

    /** Ein formatierter Entwurf öffnet wieder formatiert, mit seinen Bildern — und ohne sie erneut abzulegen. */
    @Test
    fun ein_formatierter_entwurf_oeffnet_formatiert() =
        runTest(haupt.dispatcher) {
            formatiert = true
            val erst = antwort()
            erst.zustand.value.editor!!.bildEinfuegen(
                hilfe.bildVorbereiten(DraftFile("logo.png", "image/png", byteArrayOf(1))),
            )
            testScheduler.advanceUntilIdle()
            val vorher = gespeichert!!.document!!
            ablauf.clear()
            val entwurf = Schreibauftrag.Entwurf("o1", "s1")
            val weiter = SchreibenViewModel(quelle(kern), entwurf, backgroundScope, XmlTexts.GERMAN, hilfe)
            testScheduler.advanceUntilIdle()
            val stand = weiter.zustand.value
            assertTrue(stand.fortgesetzt)
            assertEquals(vorher, stand.editor!!.dokument())
            assertEquals(null, stand.inhalt!!.document)
            assertTrue("das Bild ist da", stand.editor.bild("bild.logo.png@rustymail") != null)
            stand.editor.anwenden { von, bis -> einsetzen(von, bis, Formtext("x")) }
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("speichern e7 4"), ablauf)
        }

    @Test
    fun ein_fortgesetzter_entwurf_heisst_nach_seinem_betreff() {
        val de = XmlTexts.GERMAN
        assertEquals("Neue Nachricht", titel(de, ComposeKind.NEW, fortgesetzt = false, betreff = "Treffen"))
        assertEquals("Antworten", titel(de, ComposeKind.REPLY, fortgesetzt = false, betreff = "Re: Treffen"))
        assertEquals("Treffen", titel(de, ComposeKind.NEW, fortgesetzt = true, betreff = " Treffen "))
        assertEquals("Re: Treffen", titel(de, ComposeKind.REPLY, fortgesetzt = true, betreff = "Re: Treffen"))
        assertEquals("Entwurf", titel(de, ComposeKind.NEW, fortgesetzt = true, betreff = ""))
        assertEquals("Entwurf", titel(de, null, fortgesetzt = true, betreff = null))
    }
}

/** Mehrzeiliger Text Zeile für Zeile: lesbarer als Ketten aus \n. */
private fun zeilen(vararg zeile: String) = zeile.joinToString("\n")

private const val GRENZE = 16
