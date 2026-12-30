@file:OptIn(ExperimentalCoroutinesApi::class)

package de.rustymail.app.einstellungen

import de.rustymail.app.Hauptthread
import de.rustymail.app.SchreibhilfeAttrappe
import de.rustymail.app.XmlTexts
import de.rustymail.app.lauf
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.core.AccountArea
import de.rustymail.core.AccountChange
import de.rustymail.core.AccountSettings
import de.rustymail.core.AuthMethod
import de.rustymail.core.BlockKind
import de.rustymail.core.ComposeDocument
import de.rustymail.core.ComposeImage
import de.rustymail.core.ConnectionSettings
import de.rustymail.core.CoreInterface
import de.rustymail.core.DraftFile
import de.rustymail.core.Health
import de.rustymail.core.MailProtocol
import de.rustymail.core.NewAccount
import de.rustymail.core.Provider
import de.rustymail.core.Signature
import de.rustymail.core.SignatureKind
import de.rustymail.core.TlsMode
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class KontoViewModelTest {
    @get:Rule val haupt = Hauptthread()

    private val bearbeitet = mutableListOf<AccountChange>()
    private val signaturen = mutableListOf<String?>()
    private val entfernt = mutableListOf<String>()

    private val kern =
        object : CoreInterface by unbenutzterKern() {
            override suspend fun accountSettings(accountId: String) =
                AccountSettings(
                    id = accountId,
                    label = "abgleich@localhost",
                    address = "abgleich@localhost",
                    senderName = null,
                    protocol = MailProtocol.IMAP,
                    connection =
                        ConnectionSettings(
                            "10.0.2.2",
                            3993u,
                            "abgleich@localhost",
                            TlsMode.TLS,
                            null,
                            AuthMethod.PASSWORD,
                            anbieter,
                            null,
                            null,
                        ),
                    signature = null,
                    area = AccountArea.BUSINESS,
                )

            override suspend fun setAccountArea(
                accountId: String,
                area: AccountArea,
            ) {
                areas += accountId to area
            }

            override suspend fun checkDraft(
                draft: NewAccount,
                accountId: String?,
            ): Health {
                geprueft += draft to accountId
                return befund
            }

            override suspend fun checkConnection(accountId: String): Health {
                zugangGeprueft += accountId
                return befund
            }

            override suspend fun editAccount(
                accountId: String,
                change: AccountChange,
            ) {
                bearbeitet += change
            }

            override suspend fun setSignature(
                accountId: String,
                signature: String?,
            ) {
                signaturen += signature
            }

            override suspend fun removeAccount(accountId: String) {
                entfernt += accountId
            }

            override suspend fun signature(accountId: String) = htmlStand

            override suspend fun setSignatureKind(
                accountId: String,
                kind: SignatureKind,
            ): Signature {
                arten += kind
                return htmlStand.copy(kind = kind)
            }

            override suspend fun setSignatureDocument(
                accountId: String,
                document: ComposeDocument,
                images: List<ComposeImage>,
            ): Signature {
                dokumente += document
                abgelegt += images
                return htmlStand.copy(kind = SignatureKind.HTML)
            }

            override suspend fun composeFormat(accountId: String) = formatiert

            override suspend fun setComposeFormat(
                accountId: String,
                formatted: Boolean,
            ) {
                schreibweisen += formatted
            }

            override suspend fun adoptSignatureImages(accountId: String): Signature {
                htmlStand =
                    htmlStand.copy(
                        html = htmlStand.html?.replace("https://logo.example/a.png", "cid:signatur.1@rustymail"),
                        remoteImages = 0u,
                        hints = emptyList(),
                    )
                return htmlStand
            }
        }

    private val areas = mutableListOf<Pair<String, AccountArea>>()
    private val geprueft = mutableListOf<Pair<NewAccount, String?>>()
    private val zugangGeprueft = mutableListOf<String>()
    private var befund: Health = Health.Good
    private var anbieter: Provider? = null
    private val arten = mutableListOf<SignatureKind>()
    private val dokumente = mutableListOf<ComposeDocument>()
    private val abgelegt = mutableListOf<ComposeImage>()
    private val schreibweisen = mutableListOf<Boolean>()
    private var formatiert = true
    private val hilfe = SchreibhilfeAttrappe()
    private var htmlStand =
        Signature(
            kind = SignatureKind.TEXT,
            text = null,
            html = null,
            images = emptyList(),
            textVersion = "",
            remoteImages = 0u,
            hints = emptyList(),
        )

    /** Importiertes HTML steht bereinigt im Editor, gespeichert wird das Dokument samt neuer Bilder. */
    @Test
    fun html_signatur_wird_importiert_bearbeitet_und_als_dokument_gespeichert() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1", hilfe, XmlTexts.GERMAN)
            testScheduler.advanceUntilIdle()
            assertEquals(SignatureKind.TEXT, konto.zustand.value.signaturart)
            konto.htmlImportieren("<p><b>Lena</b> Sommer</p><table><tr><td>Logo</td></tr></table><script>x()</script>")
            var stand = konto.zustand.value
            assertEquals(SignatureKind.HTML, stand.signaturart)
            assertEquals(listOf("Beim Bereinigen entfernt: Skripte."), stand.hinweise)
            val editor = stand.editor!!
            val dokument = editor.dokument()
            assertEquals(listOf(lauf("Lena").copy(bold = true), lauf(" Sommer")), dokument.blocks[0].runs)
            assertTrue("die Tabelle bleibt bewahrt", dokument.blocks[1].kind is BlockKind.Preserved)

            konto.bildEinfuegen(DraftFile("logo.png", "image/png", byteArrayOf(1, 2, 3)))
            konto.formatiertWaehlen(false)
            konto.speichern()
            testScheduler.advanceUntilIdle()
            stand = konto.zustand.value
            assertEquals(Fertig.GESPEICHERT, stand.fertig)
            val gespeichert = dokumente.single()
            assertEquals(
                "das Bild steht im Dokument",
                "bild.logo.png@rustymail",
                gespeichert.blocks
                    .flatMap { it.runs }
                    .firstNotNullOf { it.image }
                    .contentId,
            )
            assertEquals(listOf("logo.png"), abgelegt.map { it.fileName })
            assertEquals(listOf(false), schreibweisen)
            assertEquals("die Art geht über das Dokument, nicht als TEXT", emptyList<SignatureKind>(), arten)
        }

    /** Fremde Bilder zeigt der Editor nicht; „Bilder übernehmen“ holt sie und lädt die Signatur neu. */
    @Test
    fun fremde_bilder_werden_uebernommen_und_der_editor_neu_geladen() =
        runTest(haupt.dispatcher) {
            htmlStand =
                htmlStand.copy(
                    kind = SignatureKind.HTML,
                    html = "<p>Lena</p><img src=\"https://logo.example/a.png\">",
                    remoteImages = 1u,
                )
            val konto = KontoViewModel(quelle(kern), "k1", hilfe, XmlTexts.GERMAN)
            testScheduler.advanceUntilIdle()
            val vorher = konto.zustand.value.editor
            assertEquals(
                1u,
                konto.zustand.value.htmlSignatur
                    ?.remoteImages,
            )
            konto.bilderUebernehmen()
            testScheduler.advanceUntilIdle()
            val stand = konto.zustand.value
            assertEquals(0u, stand.htmlSignatur?.remoteImages)
            assertTrue("neu geladen", stand.editor !== vorher)
        }

    /** Die Schreibweise des Kontos steht im Schalter, wie der Kern sie hat. */
    @Test
    fun die_schreibweise_kommt_vom_kern() =
        runTest(haupt.dispatcher) {
            formatiert = false
            val konto = KontoViewModel(quelle(kern), "k1", hilfe, XmlTexts.GERMAN)
            testScheduler.advanceUntilIdle()
            assertEquals(false, konto.zustand.value.formatiert)
        }

    /** Zurück auf Text: Die Art geht an den Kern, die formatierte Fassung bleibt dort liegen. */
    @Test
    fun zurueck_auf_text_setzt_nur_die_art() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1", hilfe, XmlTexts.GERMAN)
            testScheduler.advanceUntilIdle()
            konto.signaturartWaehlen(SignatureKind.TEXT)
            konto.speichern()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf(SignatureKind.TEXT), arten)
            assertEquals(emptyList<ComposeDocument>(), dokumente)
            assertEquals(listOf(true), schreibweisen)
        }

    @Test
    fun speichern_schreibt_konto_und_signatur() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1", hilfe, XmlTexts.GERMAN)
            testScheduler.advanceUntilIdle()
            konto.beschriftungAendern("Testkonto")
            konto.signaturAendern("Viele Grüße\nLena")
            konto.aendern { it.copy(absendername = "Lena Sommer") }
            konto.speichern()
            testScheduler.advanceUntilIdle()
            assertEquals("Testkonto", bearbeitet.single().label)
            assertEquals("Lena Sommer", bearbeitet.single().senderName)
            assertEquals(null, bearbeitet.single().secret)
            assertEquals(listOf<String?>("Viele Grüße\nLena"), signaturen)
            assertEquals(Fertig.GESPEICHERT, konto.zustand.value.fertig)
        }

    /** The stored area is shown, and only another choice is written. */
    @Test
    fun the_area_is_written_only_when_it_was_changed() =
        runTest(haupt.dispatcher) {
            val untouched = KontoViewModel(quelle(kern), "k1", hilfe, XmlTexts.GERMAN)
            testScheduler.advanceUntilIdle()
            assertEquals(AccountArea.BUSINESS, untouched.zustand.value.area)
            untouched.speichern()
            testScheduler.advanceUntilIdle()
            assertEquals(Fertig.GESPEICHERT, untouched.zustand.value.fertig)
            assertEquals(emptyList<Pair<String, AccountArea>>(), areas)

            val changed = KontoViewModel(quelle(kern), "k1", hilfe, XmlTexts.GERMAN)
            testScheduler.advanceUntilIdle()
            changed.chooseArea(AccountArea.PRIVATE)
            assertEquals("applies with Speichern", emptyList<Pair<String, AccountArea>>(), areas)
            changed.speichern()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("k1" to AccountArea.PRIVATE), areas)
        }

    /** Geprüft wird das Formular, nicht das Gespeicherte — und nichts davon gespeichert. */
    @Test
    fun pruefen_nimmt_das_formular_und_speichert_nichts() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1", hilfe, XmlTexts.GERMAN)
            testScheduler.advanceUntilIdle()
            konto.aendern { it.copy(imapHost = "neu.example") }
            konto.pruefen()
            testScheduler.advanceUntilIdle()
            val (entwurf, kontoId) = geprueft.single()
            assertEquals("neu.example", entwurf.connection.host)
            assertEquals("leer heisst: das gespeicherte Passwort", "", entwurf.secret)
            assertEquals("k1", kontoId)
            val stand = konto.zustand.value
            assertEquals(Pruefung(true, "Anmeldung klappt: Posteingang und Postausgang."), stand.pruefung)
            assertEquals(false, stand.prueft)
            assertEquals(emptyList<AccountChange>(), bearbeitet)
            // Eine Änderung danach macht das Ergebnis ungültig.
            konto.aendern { it.copy(imapHost = "anders.example") }
            assertEquals(null, konto.zustand.value.pruefung)
        }

    @Test
    fun ein_fehlschlag_nennt_den_grund() =
        runTest(haupt.dispatcher) {
            befund = Health.Broken("Passwort abgelehnt")
            val konto = KontoViewModel(quelle(kern), "k1", hilfe, XmlTexts.GERMAN)
            testScheduler.advanceUntilIdle()
            konto.pruefen()
            testScheduler.advanceUntilIdle()
            assertEquals(Pruefung(false, "Passwort abgelehnt"), konto.zustand.value.pruefung)
        }

    @Test
    fun wer_waehrend_der_pruefung_tippt_bekommt_kein_altes_ergebnis() =
        runTest(haupt.dispatcher) {
            val konto = KontoViewModel(quelle(kern), "k1", hilfe, XmlTexts.GERMAN)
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
            anbieter = Provider.GOOGLE
            befund = Health.LoginRequired("Bitte neu anmelden")
            val konto = KontoViewModel(quelle(kern), "k1", hilfe, XmlTexts.GERMAN)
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
            val konto = KontoViewModel(quelle(kern), "k1", hilfe, XmlTexts.GERMAN)
            testScheduler.advanceUntilIdle()
            konto.entfernen()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("k1"), entfernt)
            assertEquals(Fertig.ENTFERNT, konto.zustand.value.fertig)
        }

    /** Signing off at the server needs the login, which goes with the account. */
    @Test
    fun before_removal_the_server_is_told_while_the_account_exists() =
        runTest(haupt.dispatcher) {
            val seen = mutableListOf<String>()
            val konto =
                KontoViewModel(quelle(kern), "k1", hilfe, XmlTexts.GERMAN) { seen += "$it, removed so far: $entfernt" }
            testScheduler.advanceUntilIdle()
            konto.entfernen()
            testScheduler.advanceUntilIdle()
            assertEquals(listOf("k1, removed so far: []"), seen)
            assertEquals(listOf("k1"), entfernt)
        }
}
