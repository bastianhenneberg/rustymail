@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.einstellungen

import de.rustymail.app.Hauptthread
import de.rustymail.app.SchreibhilfeAttrappe
import de.rustymail.app.lauf
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.kern.Anbieter
import de.rustymail.kern.Anmeldeart
import de.rustymail.kern.Bild
import de.rustymail.kern.Blockart
import de.rustymail.kern.Datei
import de.rustymail.kern.Gesundheit
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Kontoaenderung
import de.rustymail.kern.Kontoeinstellungen
import de.rustymail.kern.Kontoentwurf
import de.rustymail.kern.Protokoll
import de.rustymail.kern.Schreibdokument
import de.rustymail.kern.Signatur
import de.rustymail.kern.Signaturart
import de.rustymail.kern.Verbindungsdaten
import de.rustymail.kern.Verschluesselung
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class KontoViewModelTest {
    @get:Rule val haupt = Hauptthread()

    private val bearbeitet = mutableListOf<Kontoaenderung>()
    private val signaturen = mutableListOf<String?>()
    private val entfernt = mutableListOf<String>()

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override suspend fun kontoEinstellungen(kontoId: String) =
                Kontoeinstellungen(
                    id = kontoId,
                    beschriftung = "abgleich@localhost",
                    adresse = "abgleich@localhost",
                    absendername = null,
                    protokoll = Protokoll.IMAP,
                    verbindung =
                        Verbindungsdaten(
                            "10.0.2.2",
                            3993u,
                            "abgleich@localhost",
                            Verschluesselung.TLS,
                            null,
                            Anmeldeart.PASSWORT,
                            anbieter,
                            null,
                            null,
                        ),
                    signatur = null,
                )

            override suspend fun entwurfPruefen(
                entwurf: Kontoentwurf,
                kontoId: String?,
            ): Gesundheit {
                geprueft += entwurf to kontoId
                return befund
            }

            override suspend fun verbindungPruefen(kontoId: String): Gesundheit {
                zugangGeprueft += kontoId
                return befund
            }

            override suspend fun kontoBearbeiten(
                kontoId: String,
                aenderung: Kontoaenderung,
            ) {
                bearbeitet += aenderung
            }

            override suspend fun signaturSetzen(
                kontoId: String,
                signatur: String?,
            ) {
                signaturen += signatur
            }

            override suspend fun kontoEntfernen(kontoId: String) {
                entfernt += kontoId
            }

            override suspend fun signatur(kontoId: String) = htmlStand

            override suspend fun signaturArtSetzen(
                kontoId: String,
                art: Signaturart,
            ): Signatur {
                arten += art
                return htmlStand.copy(art = art)
            }

            override suspend fun signaturDokumentSetzen(
                kontoId: String,
                dokument: Schreibdokument,
                bilder: List<Bild>,
            ): Signatur {
                dokumente += dokument
                abgelegt += bilder
                return htmlStand.copy(art = Signaturart.HTML)
            }

            override suspend fun schreibweise(kontoId: String) = formatiert

            override suspend fun schreibweiseSetzen(
                kontoId: String,
                formatiert: Boolean,
            ) {
                schreibweisen += formatiert
            }

            override suspend fun signaturBilderUebernehmen(kontoId: String): Signatur {
                htmlStand =
                    htmlStand.copy(
                        html = htmlStand.html?.replace("https://logo.example/a.png", "cid:signatur.1@rustymail"),
                        fremdeBilder = 0u,
                        hinweise = emptyList(),
                    )
                return htmlStand
            }
        }

    private val geprueft = mutableListOf<Pair<Kontoentwurf, String?>>()
    private val zugangGeprueft = mutableListOf<String>()
    private var befund: Gesundheit = Gesundheit.Gut
    private var anbieter: Anbieter? = null
    private val arten = mutableListOf<Signaturart>()
    private val dokumente = mutableListOf<Schreibdokument>()
    private val abgelegt = mutableListOf<Bild>()
    private val schreibweisen = mutableListOf<Boolean>()
    private var formatiert = true
    private val hilfe = SchreibhilfeAttrappe()
    private var htmlStand =
        Signatur(
            art = Signaturart.TEXT,
            text = null,
            html = null,
            bilder = emptyList(),
            textfassung = "",
            fremdeBilder = 0u,
            hinweise = emptyList(),
        )

    /** Importiertes HTML steht bereinigt im Editor, gespeichert wird das Dokument samt neuer Bilder. */
    @Test
    fun html_signatur_wird_importiert_bearbeitet_und_als_dokument_gespeichert() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1", hilfe)
            testScheduler.advanceUntilIdle()
            assertEquals(Signaturart.TEXT, konto.zustand.value.signaturart)
            konto.htmlImportieren("<p><b>Lena</b> Sommer</p><table><tr><td>Logo</td></tr></table><script>x()</script>")
            var stand = konto.zustand.value
            assertEquals(Signaturart.HTML, stand.signaturart)
            assertEquals(listOf("Beim Bereinigen entfernt: Skripte."), stand.hinweise)
            val editor = stand.editor!!
            val dokument = editor.dokument()
            assertEquals(listOf(lauf("Lena").copy(fett = true), lauf(" Sommer")), dokument.bloecke[0].laeufe)
            assertTrue("die Tabelle bleibt bewahrt", dokument.bloecke[1].art is Blockart.Bewahrt)

            konto.bildEinfuegen(Datei("logo.png", "image/png", byteArrayOf(1, 2, 3)))
            konto.formatiertWaehlen(false)
            konto.speichern()
            testScheduler.advanceUntilIdle()
            stand = konto.zustand.value
            assertEquals(Fertig.GESPEICHERT, stand.fertig)
            val gespeichert = dokumente.single()
            assertEquals(
                "das Bild steht im Dokument",
                "bild.logo.png@rustymail",
                gespeichert.bloecke
                    .flatMap { it.laeufe }
                    .firstNotNullOf { it.bild }
                    .contentId,
            )
            assertEquals(listOf("logo.png"), abgelegt.map { it.dateiname })
            assertEquals(listOf(false), schreibweisen)
            assertEquals("die Art geht über das Dokument, nicht als TEXT", emptyList<Signaturart>(), arten)
        }

    /** Fremde Bilder zeigt der Editor nicht; „Bilder übernehmen“ holt sie und lädt die Signatur neu. */
    @Test
    fun fremde_bilder_werden_uebernommen_und_der_editor_neu_geladen() =
        runTest(haupt.dispatcher) {
            htmlStand =
                htmlStand.copy(
                    art = Signaturart.HTML,
                    html = "<p>Lena</p><img src=\"https://logo.example/a.png\">",
                    fremdeBilder = 1u,
                )
            val konto = KontoViewModel(quelle(kern), "k1", hilfe)
            testScheduler.advanceUntilIdle()
            val vorher = konto.zustand.value.editor
            assertEquals(
                1u,
                konto.zustand.value.htmlSignatur
                    ?.fremdeBilder,
            )
            konto.bilderUebernehmen()
            testScheduler.advanceUntilIdle()
            val stand = konto.zustand.value
            assertEquals(0u, stand.htmlSignatur?.fremdeBilder)
            assertTrue("neu geladen", stand.editor !== vorher)
        }

    /** Die Schreibweise des Kontos steht im Schalter, wie der Kern sie hat. */
    @Test
    fun die_schreibweise_kommt_vom_kern() =
        runTest(haupt.dispatcher) {
            formatiert = false
            val konto = KontoViewModel(quelle(kern), "k1", hilfe)
            testScheduler.advanceUntilIdle()
            assertEquals(false, konto.zustand.value.formatiert)
        }

    /** Zurück auf Text: Die Art geht an den Kern, die formatierte Fassung bleibt dort liegen. */
    @Test
    fun zurueck_auf_text_setzt_nur_die_art() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1", hilfe)
            testScheduler.advanceUntilIdle()
            konto.signaturartWaehlen(Signaturart.TEXT)
            konto.speichern()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf(Signaturart.TEXT), arten)
            assertEquals(emptyList<Schreibdokument>(), dokumente)
            assertEquals(listOf(true), schreibweisen)
        }

    @Test
    fun speichern_schreibt_konto_und_signatur() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1", hilfe)
            testScheduler.advanceUntilIdle()
            konto.beschriftungAendern("Testkonto")
            konto.signaturAendern("Viele Grüße\nLena")
            konto.aendern { it.copy(absendername = "Lena Sommer") }
            konto.speichern()
            testScheduler.advanceUntilIdle()
            assertEquals("Testkonto", bearbeitet.single().beschriftung)
            assertEquals("Lena Sommer", bearbeitet.single().absendername)
            assertEquals(null, bearbeitet.single().geheimnis)
            assertEquals(listOf<String?>("Viele Grüße\nLena"), signaturen)
            assertEquals(Fertig.GESPEICHERT, konto.zustand.value.fertig)
        }

    /** Geprüft wird das Formular, nicht das Gespeicherte — und nichts davon gespeichert. */
    @Test
    fun pruefen_nimmt_das_formular_und_speichert_nichts() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1", hilfe)
            testScheduler.advanceUntilIdle()
            konto.aendern { it.copy(imapHost = "neu.example") }
            konto.pruefen()
            testScheduler.advanceUntilIdle()
            val (entwurf, kontoId) = geprueft.single()
            assertEquals("neu.example", entwurf.verbindung.host)
            assertEquals("leer heisst: das gespeicherte Passwort", "", entwurf.geheimnis)
            assertEquals("k1", kontoId)
            val stand = konto.zustand.value
            assertEquals(Pruefung(true, "Anmeldung klappt: Posteingang und Postausgang."), stand.pruefung)
            assertEquals(false, stand.prueft)
            assertEquals(emptyList<Kontoaenderung>(), bearbeitet)
            // Eine Änderung danach macht das Ergebnis ungültig.
            konto.aendern { it.copy(imapHost = "anders.example") }
            assertEquals(null, konto.zustand.value.pruefung)
        }

    @Test
    fun ein_fehlschlag_nennt_den_grund() =
        runTest(haupt.dispatcher) {
            befund = Gesundheit.Kaputt("Passwort abgelehnt")
            val konto = KontoViewModel(quelle(kern), "k1", hilfe)
            testScheduler.advanceUntilIdle()
            konto.pruefen()
            testScheduler.advanceUntilIdle()
            assertEquals(Pruefung(false, "Passwort abgelehnt"), konto.zustand.value.pruefung)
        }

    @Test
    fun wer_waehrend_der_pruefung_tippt_bekommt_kein_altes_ergebnis() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1", hilfe)
            testScheduler.advanceUntilIdle()
            konto.pruefen()
            konto.aendern { it.copy(imapHost = "anders.example") }
            testScheduler.advanceUntilIdle()
            assertEquals(1, geprueft.size)
            assertEquals(null, konto.zustand.value.pruefung)
            assertEquals(false, konto.zustand.value.prueft)
        }

    /** Server und Zugang gehören dort dem Anbieter: Geprüft wird, was gespeichert ist. */
    @Test
    fun ein_browserkonto_prueft_den_gespeicherten_zugang() =
        runTest(haupt.dispatcher) {
            anbieter = Anbieter.GOOGLE
            befund = Gesundheit.AnmeldungNoetig("Bitte neu anmelden")
            val konto = KontoViewModel(quelle(kern), "k1", hilfe)
            testScheduler.advanceUntilIdle()
            konto.pruefen()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("k1"), zugangGeprueft)
            assertEquals(0, geprueft.size)
            assertEquals(Pruefung(false, "Bitte neu anmelden"), konto.zustand.value.pruefung)
        }

    @Test
    fun entfernen_entfernt() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1", hilfe)
            testScheduler.advanceUntilIdle()
            konto.entfernen()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("k1"), entfernt)
            assertEquals(Fertig.ENTFERNT, konto.zustand.value.fertig)
        }
}
