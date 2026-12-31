package de.rustymail.app.lesen

import android.graphics.Rect
import android.net.Uri
import android.util.TypedValue
import android.view.View
import android.view.ViewGroup
import android.webkit.WebSettings
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import de.rustymail.app.kern.AttachmentPlace
import de.rustymail.app.materialDismiss
import de.rustymail.app.nachricht
import de.rustymail.app.ordner
import de.rustymail.core.AttachmentInfo
import de.rustymail.core.Block
import de.rustymail.core.Body
import de.rustymail.core.ComposeKind
import de.rustymail.core.FolderRole
import de.rustymail.core.MailDocument
import de.rustymail.core.MessageInfo
import de.rustymail.core.QuoteFold
import de.rustymail.core.RemoteContentPermission
import de.rustymail.core.RemoteContentState
import de.rustymail.core.TextSection
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

@RunWith(RobolectricTestRunner::class)
class GespraechScreenTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var gezeigt = 0
    private var summarized = 0
    private val asked = mutableListOf<String>()
    private val opened = mutableListOf<String>()
    private val geschrieben = mutableListOf<Pair<ComposeKind, String>>()
    private val freigegeben = mutableListOf<Pair<String, Boolean>>()
    private val gefragt = mutableListOf<Pair<String, String>>()

    private val aktionen =
        object : GespraechAktionen {
            override fun zurueck() = Unit

            override fun schreiben(
                art: ComposeKind,
                nachricht: MessageInfo,
            ) {
                geschrieben += art to nachricht.id
            }

            override fun umklappen(schritt: (Stapel) -> Stapel) = Unit

            override fun markieren() = Unit

            override fun ungelesen() = Unit

            override fun archivieren() = Unit

            override fun loeschen() = Unit

            override fun schlummern(bis: Long) = Unit

            override fun ordnerHolen() = Unit

            override fun summarize() {
                summarized++
            }

            override fun suggestReply() {
                asked += "reply"
            }

            override fun reviseReply(instruction: String) {
                asked += "revise $instruction"
            }

            override fun openReply() {
                asked += "open"
            }

            override fun closeReply() = Unit

            override fun suggestFolder() {
                asked += "folder"
            }

            override fun moveToSuggested(folder: Suggestion.Folder) {
                asked += "move ${folder.folderId}"
            }

            override fun closeFolder() = Unit

            override fun closeSummary() = Unit

            override fun assistantSettings() = Unit

            override fun openAttachment(anhang: AttachmentInfo) {
                opened += anhang.id
            }

            override fun shareAttachment(anhang: AttachmentInfo) = Unit

            override fun verschieben(nachOrdnerId: String) {
                asked += "move to $nachOrdnerId"
            }

            override fun meldungGezeigt() {
                gezeigt++
            }
        }

    private val bilder =
        object : Bilderquelle {
            override val erlaubt = MutableStateFlow(emptySet<String>())
            override val stand = MutableStateFlow(emptyMap<String, RemoteContentState>())

            override fun erlauben(nachrichtId: String) = erlaubt.update { it + nachrichtId }

            override fun freigeben(
                absender: String,
                immer: Boolean,
            ) {
                freigegeben += absender to immer
            }

            override fun anfrage(
                nachrichtId: String,
                adresse: String,
            ): Abschottung.Antwort {
                gefragt += nachrichtId to adresse
                return Abschottung.Antwort.ABGELEHNT
            }
        }

    private fun absatz(
        text: String,
        ebene: UInt = 0u,
    ) = Block.Paragraph(schlicht(text), ebene)

    private fun schlicht(text: String) = listOf(TextSection(text, bold = false, italic = false, link = null))

    private val html =
        Body.Html(
            document =
                MailDocument(
                    listOf(
                        Block.Heading(1u, schlicht("Werkstattbrief")),
                        absatz("Liebe Leserin"),
                        Block.ListItem(schlicht("Neue Hobelbank"), 0u, null),
                        absatz("Das Holz arbeitet immer", ebene = 1u),
                        Block.ComposeImage("https://example.org/logo.png", "Logo"),
                        Block.TableRow(listOf("Termin", "Ort"), headerLine = true),
                    ),
                ),
            textFallback = "",
            html = "",
        )

    /** In der Kopfleiste blieben neben fünf Knöpfen ein paar Zeichen davon übrig (#11656). */
    @Test
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun der_betreff_steht_einmal_und_ganz_ueber_den_nachrichten() {
        val lang = "Rückfrage zum Angebot für die Grünflächenpflege am Standort Nord im nächsten Frühjahr"
        val zustand = GespraechZustand(nachrichten = listOf(nachricht("n1", Body.Text("Guten Tag"))), laedt = false)
        compose.setContent { GespraechScreen(lang, zustand, aktionen, bilder) }
        val betreff = compose.onNodeWithText(lang).getBoundsInRoot()
        val knoepfe = compose.onNodeWithContentDescription("Archivieren").getBoundsInRoot()
        assertTrue("unter der Kopfleiste", betreff.top >= knoepfe.bottom)
        val zeilen = mutableListOf<TextLayoutResult>()
        compose.onNodeWithText(lang).performSemanticsAction(SemanticsActions.GetTextLayoutResult) { messen ->
            assertTrue(messen(zeilen))
        }
        assertFalse("nicht abgeschnitten", zeilen.single().hasVisualOverflow)
        assertTrue("mehrzeilig", zeilen.single().lineCount > 1)
    }

    /** The assistant's suggestion stands above the messages, marked as one; the menu asks for it. */
    @Test
    fun a_summary_is_marked_as_a_suggestion_and_the_menu_asks_for_one() {
        val zustand = GespraechZustand(nachrichten = listOf(nachricht("n1", Body.Text("Guten Tag"))), laedt = false)
        val summary =
            SummaryState(available = true, shown = Summary.Done("Lena fragt nach einem Termin.", "von Ollama qwen3:8b"))
        compose.setContent { GespraechScreen("Betreff", zustand, aktionen, bilder, ReadingLook(summary = summary)) }
        compose.onNodeWithText("Zusammenfassung · Vorschlag von Ollama qwen3:8b").assertExists()
        compose.onNodeWithText("Lena fragt nach einem Termin.").assertExists()
        compose.onNodeWithContentDescription("Mehr").performClick()
        compose.onNodeWithText("Zusammenfassen").performClick()
        assertEquals(1, summarized)
    }

    /** As on iOS and in the menu of the list; the state has no such folder in the spam folder itself (#12070). */
    @Test
    fun the_menu_moves_to_spam_where_there_is_somewhere_to_move() {
        val state = GespraechZustand(nachrichten = listOf(nachricht("n1", Body.Text("Guten Tag"))), laedt = false)
        var shown by mutableStateOf(state.copy(spamFolder = ordner("Junk", FolderRole.SPAM)))
        compose.setContent { GespraechScreen("Betreff", shown, aktionen, bilder) }
        compose.onNodeWithContentDescription("Mehr").performClick()
        compose.onNodeWithText("Als Spam").performClick()
        assertEquals(listOf("move to k1/Junk"), asked)
        shown = state
        compose.onNodeWithContentDescription("Mehr").performClick()
        compose.onNodeWithText("Als ungelesen markieren").assertIsDisplayed()
        compose.onNodeWithText("Als Spam").assertDoesNotExist()
    }

    /** Asking and moving are two taps; the folder card alone moves nothing. */
    @Test
    fun suggestions_wait_for_a_tap() {
        val zustand = GespraechZustand(nachrichten = listOf(nachricht("n1", Body.Text("Guten Tag"))), laedt = false)
        val suggestions =
            ConversationSuggestions(
                reply = Suggestion.Reply("Gern.", "von Claude", "n1"),
                folder = Suggestion.Folder("k1/Kunden", "Kunden / Müller", "von Claude"),
            )
        val look = ReadingLook(summary = SummaryState(available = true), suggestions = suggestions)
        compose.setContent { GespraechScreen("Betreff", zustand, aktionen, bilder, look) }
        assertEquals(emptyList<String>(), asked)
        compose.onNodeWithText("Gern.").assertExists()
        compose.onNodeWithText("Ändern").assertIsNotEnabled()
        compose.onNodeWithText("Als Antwort öffnen").performScrollTo().performClick()
        val move = "Verschieben nach Kunden / Müller"
        compose.onNode(hasScrollToNodeAction()).performScrollToNode(hasText(move))
        compose.onNodeWithText(move).performClick()
        compose.onNodeWithContentDescription("Mehr").performClick()
        compose.onNodeWithText("Ordner vorschlagen").performClick()
        assertEquals(listOf("open", "move k1/Kunden", "folder"), asked)
        assertEquals(emptyList<Pair<ComposeKind, String>>(), geschrieben)
    }

    /** As on the desktop: the instruction stays until it is worked in, the old text while a new one is written. */
    @Test
    fun a_suggested_reply_is_revised_in_the_card() {
        val zustand = GespraechZustand(nachrichten = listOf(nachricht("n1", Body.Text("Guten Tag"))), laedt = false)
        var reply by mutableStateOf(Suggestion.Reply("Gern.", "von Claude", "n1"))
        compose.setContent {
            val look = ReadingLook(suggestions = ConversationSuggestions(reply))
            GespraechScreen("Betreff", zustand, aktionen, bilder, look)
        }
        val field = compose.onNode(hasSetTextAction())
        field.performScrollTo().performTextInput("fünf Termine")
        compose.onNodeWithText("Ändern").performScrollTo().performClick()
        assertEquals(listOf("revise fünf Termine"), asked)

        reply = reply.copy(revising = "Claude überarbeitet den Vorschlag …")
        compose.onNodeWithText("Gern.").assertExists()
        compose.onNodeWithText("Claude überarbeitet den Vorschlag …").assertExists()
        compose.onNodeWithText("Als Antwort öffnen").assertIsNotEnabled()

        reply = reply.copy(revising = null, problem = Summary.Failed("Zu lang.", toSettings = false))
        compose.onNodeWithText("Zu lang.").assertExists()
        field.assert(hasText("fünf Termine"))

        reply = Suggestion.Reply("Montag oder Dienstag?", "von Claude", "n1", listOf("fünf Termine"))
        compose.onNodeWithText("Montag oder Dienstag?").assertExists()
        compose.onNodeWithText("Eingearbeitet: fünf Termine").assertExists()
        field.assert(hasText("fünf Termine").not())
    }

    @Test
    fun no_fitting_folder_is_said_and_an_own_message_can_be_answered() {
        val mine = nachricht("n1", Body.Text("Guten Tag")).copy(fromMe = true)
        val look =
            ReadingLook(
                summary = SummaryState(available = true),
                suggestions = ConversationSuggestions(folder = Suggestion.NoFolder("von Claude")),
            )
        compose.setContent {
            GespraechScreen("Betreff", GespraechZustand(listOf(mine), laedt = false), aktionen, bilder, look)
        }
        compose.onNodeWithText("Kein passender Ordner").assertExists()
        compose.onNodeWithContentDescription("Mehr").performClick()
        compose.onNodeWithText("Antwort vorschlagen").performClick()
        assertEquals(listOf("reply"), asked)
    }

    /** Counter-check: with the assistant off the menu does not offer it. */
    @Test
    fun without_a_source_there_is_no_summarize() {
        val zustand = GespraechZustand(nachrichten = listOf(nachricht("n1", Body.Text("Guten Tag"))), laedt = false)
        compose.setContent { GespraechScreen("Betreff", zustand, aktionen, bilder) }
        compose.onNodeWithContentDescription("Mehr").performClick()
        compose.onNodeWithText("Zusammenfassen").assertDoesNotExist()
    }

    @Test
    fun eine_meldung_hat_ein_x() {
        val zustand = GespraechZustand(laedt = false, meldung = "Keine Verbindung")
        compose.setContent { GespraechScreen("Betreff", zustand, aktionen, bilder) }
        compose.onNodeWithText("Keine Verbindung").assertExists()
        compose.onNodeWithContentDescription(materialDismiss()).performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Keine Verbindung").assertDoesNotExist()
        assertEquals(1, gezeigt)
    }

    @Test
    fun das_dokument_des_kerns_wird_block_fuer_block_gezeichnet() {
        val anhang = AttachmentInfo("a1", "plan.pdf", "application/pdf", 2048u, inline = false, contentId = null)
        val brief = nachricht("n1", html).copy(attachments = listOf(anhang))
        val zustand = GespraechZustand(nachrichten = listOf(brief), laedt = false)
        compose.setContent { GespraechScreen("Brief aus der Werkstatt", zustand, aktionen, bilder) }
        compose.onNodeWithText("Liebe Leserin").assertExists()
        compose.onNodeWithText("Werkstattbrief").assertExists()
        compose.onNodeWithText("Neue Hobelbank").assertExists()
        compose.onNodeWithText("Das Holz arbeitet immer").assertExists()
        // Fremde Bilder werden nicht geladen, nur benannt.
        compose.onNodeWithText("Bild: Logo").assertExists()
        compose.onNodeWithText("Termin").assertExists()
        compose.onNodeWithText("plan.pdf").assertExists()
        compose.onNodeWithText("2 KB").assertExists()
        compose.onNodeWithText("Lena Sommer").assertExists()
    }

    /** Tapping an attachment opens it; sharing has its own button with the name. */
    @Test
    fun an_attachment_opens_on_tap_and_can_be_shared() {
        val anhang = AttachmentInfo("a1", "plan.pdf", "application/pdf", 2048u, inline = false, contentId = null)
        val brief = nachricht("n1", Body.Text("Anbei")).copy(attachments = listOf(anhang))
        compose.setContent {
            GespraechScreen("Plan", GespraechZustand(nachrichten = listOf(brief), laedt = false), aktionen, bilder)
        }
        compose.onNodeWithText("plan.pdf").performClick()
        assertEquals(listOf("a1"), opened)
        compose.onNodeWithContentDescription("plan.pdf teilen").assertExists()
    }

    /** #12060: in every message of the conversation, and at once when the choice changes. */
    @Test
    @Config(qualifiers = "+w411dp-h2000dp")
    fun the_attachments_stand_above_or_below_each_mail_as_chosen() {
        val messages =
            listOf("n1" to "Erste", "n2" to "Zweite").map { (id, text) ->
                val file =
                    AttachmentInfo("a-$id", "$text.pdf", "application/pdf", 2048u, inline = false, contentId = null)
                nachricht(id, Body.Text(text)).copy(attachments = listOf(file))
            }
        var look by mutableStateOf(ReadingLook())
        compose.setContent {
            GespraechScreen("Plan", GespraechZustand(nachrichten = messages, laedt = false), aktionen, bilder, look)
        }

        fun top(text: String) = compose.onNodeWithText(text).getBoundsInRoot().top
        for (text in listOf("Erste", "Zweite")) assertTrue(text, top("$text.pdf") < top(text))
        look = look.copy(attachmentPlace = AttachmentPlace.BELOW)
        for (text in listOf("Erste", "Zweite")) assertTrue(text, top("$text.pdf") > top(text))
        assertTrue("within its own message", top("Erste.pdf") < top("Zweite"))
    }

    @Test
    fun antworten_bezieht_sich_auf_die_letzte_nachricht() {
        val zustand =
            GespraechZustand(
                nachrichten = listOf(nachricht("n1", Body.Text("Erste")), nachricht("n2", Body.Text("Zweite"))),
                laedt = false,
            )
        compose.setContent { GespraechScreen("Betreff", zustand, aktionen, bilder) }
        compose.onNodeWithText("Erste").assertExists()
        compose.onNodeWithText("Antworten").performClick()
        compose.onNodeWithText("Weiterleiten").performClick()
        assertEquals(listOf(ComposeKind.REPLY to "n2", ComposeKind.FORWARD to "n2"), geschrieben)
    }

    private fun leisteMitSchrift(faktor: Float) {
        val zustand = GespraechZustand(nachrichten = listOf(nachricht("n1", Body.Text("Erste"))), laedt = false)
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, faktor)) {
                GespraechScreen("Betreff", zustand, aktionen, bilder)
            }
        }
        for (beschriftung in listOf("Antworten", "Allen antworten", "Weiterleiten")) {
            val satz = mutableListOf<TextLayoutResult>()
            compose
                .onNodeWithText(beschriftung, useUnmergedTree = true)
                .performSemanticsAction(SemanticsActions.GetTextLayoutResult) { messen -> assertTrue(messen(satz)) }
            assertEquals(beschriftung, 1, satz.single().lineCount)
            assertFalse("$beschriftung abgeschnitten", satz.single().hasVisualOverflow)
        }
    }

    /** „Weiterleite/n“: So brach die Leiste auf schmalen Telefonen um (#1935). */
    @Test
    @Config(qualifiers = "+w320dp-h640dp")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun die_antwortleiste_bleibt_bei_320_dp_einzeilig() = leisteMitSchrift(1f)

    @Test
    @Config(qualifiers = "+w320dp-h640dp")
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun auch_mit_grosser_systemschrift() = leisteMitSchrift(2f)

    private fun mitHtml(quelltext: String) = html.copy(html = quelltext)

    /** Die Blätter auf dem Bildschirm, von oben nach unten. */
    private fun blaetter(): List<WebView> {
        fun suchen(ansicht: View): List<WebView> =
            when (ansicht) {
                is WebView -> listOf(ansicht)
                is ViewGroup -> (0 until ansicht.childCount).flatMap { suchen(ansicht.getChildAt(it)) }
                else -> emptyList()
            }
        return compose.runOnIdle { suchen(compose.activity.window.decorView) }
    }

    private fun WebView.wand() = compose.runOnIdle { webViewClient as Wand }

    private fun WebView.quelltext() =
        wand()
            .dokument
            ?.inhalt
            ?.toString(Charsets.UTF_8)
            .orEmpty()

    /** Unfolds what the header's button hides. */
    private fun openPanel() {
        compose.onNodeWithContentDescription("Anzeige").performScrollTo().performClick()
    }

    private fun zeigen(vararg nachrichten: MessageInfo) {
        val zustand = GespraechZustand(nachrichten = nachrichten.toList(), laedt = false)
        compose.setContent { GespraechScreen("Betreff", zustand, aktionen, bilder) }
    }

    @Test
    fun eine_html_mail_steht_sofort_im_original_eine_textmail_nicht() {
        zeigen(nachricht("n2", mitHtml("<h1>Werkstattbrief</h1>")), nachricht("n1", Body.Text("Schlicht")))
        val blatt = blaetter().single()
        assertTrue(blatt.quelltext(), blatt.quelltext().contains("<h1>Werkstattbrief</h1>"))
        compose.onNodeWithText("Liebe Leserin").assertDoesNotExist()
        compose.onNodeWithText("Schlicht").assertExists()
        // Nur die HTML-Mail lässt sich umschalten.
        compose.onAllNodesWithContentDescription("Anzeige").assertCountEquals(1)
    }

    /** Without a sign an unfinished sheet looks like an empty mail. It goes before the last image has come. */
    @Test
    fun a_sheet_shows_a_progress_sign_until_there_is_something_to_see() {
        zeigen(nachricht("n1", mitHtml("<p>a</p>")))
        compose.onNodeWithTag("originalLoading").assertExists()
        val sheet = blaetter().single()
        val guardian = sheet.wand()
        compose.runOnIdle { guardian.onPageCommitVisible(sheet, Abschottung.BASIS) }
        compose.onNodeWithTag("originalLoading").assertDoesNotExist()
    }

    /** What the WebView answers `prefers-color-scheme` with: the theme of its context. */
    private fun WebView.isDark() =
        compose.runOnIdle {
            val value = TypedValue()
            assertTrue(context.theme.resolveAttribute(android.R.attr.isLightTheme, value, true))
            value.data == 0
        }

    private val announced = "<style>:root{color-scheme:light dark}</style><p style=\"color:#111\">a</p>"
    private val ownDark = "<style>@media (prefers-color-scheme:dark){p{color:#fff}}</style><p>b</p>"

    /** The sheets of both mails, the one that only announces dark first. */
    private fun sheetsAreDark(colors: ColorScheme): List<Boolean> {
        val state =
            GespraechZustand(
                nachrichten = listOf(nachricht("n1", mitHtml(announced)), nachricht("n2", mitHtml(ownDark))),
                laedt = false,
            )
        compose.setContent { MaterialTheme(colors) { GespraechScreen("Betreff", state, aktionen, bilder) } }
        return blaetter().map { it.isDark() }
    }

    /** Dark text on black, if the mail only announces `color-scheme` (#2031). */
    @Test
    fun in_dark_mode_only_a_mail_with_its_own_dark_version_is_dark() {
        assertEquals(listOf(false, true), sheetsAreDark(darkColorScheme()))
    }

    @Test
    fun in_light_mode_every_mail_is_light() {
        assertEquals(listOf(false, false), sheetsAreDark(lightColorScheme()))
    }

    /** The WebView takes its theme once; unfolding the history can bring the dark version along. */
    @Test
    fun a_sheet_follows_when_its_mail_gains_a_dark_version() {
        var html by mutableStateOf(announced)
        compose.setContent {
            MaterialTheme(darkColorScheme()) { Originalblatt(html, "n1", bilder, versagt = {}, verweis = {}) }
        }
        assertEquals(listOf(false), blaetter().map { it.isDark() })
        html = ownDark
        assertEquals(listOf(true), blaetter().map { it.isDark() })
        assertTrue(blaetter().single().quelltext().contains("<p>b</p>"))
    }

    @Test
    fun die_schlichte_ansicht_bleibt_als_umschalter() {
        zeigen(nachricht("n1", mitHtml("<h1>Werkstattbrief</h1>")))
        compose.onNodeWithText("Schlichte Ansicht").assertDoesNotExist()
        openPanel()
        compose.onNodeWithText("Schlichte Ansicht").performClick()
        compose.onNodeWithText("Liebe Leserin").assertExists()
        assertEquals(0, blaetter().size)
        compose.onNodeWithText("Originalansicht").performClick()
        compose.onNodeWithText("Liebe Leserin").assertDoesNotExist()
        assertEquals(1, blaetter().size)
    }

    @Test
    fun fremde_bilder_fragen_je_nachricht_und_sind_vorher_gesperrt() {
        val fremd = mitHtml("""<img src="https://tracker.example/p.gif">""")
        zeigen(nachricht("n1", mitHtml("<p>ohne Bilder</p>")), nachricht("n2", fremd))
        compose.onAllNodesWithText("Bilder laden").assertCountEquals(1)
        for (blatt in blaetter()) {
            assertTrue(blatt.quelltext().contains("img-src data: https://cid.rustymail.invalid;"))
        }
        compose.onNodeWithText("Bilder laden").performScrollTo().performClick()
        assertEquals(setOf("n2"), bilder.erlaubt.value)
    }

    @Test
    fun nach_der_zustimmung_laedt_nur_diese_nachricht_fremde_bilder() {
        val fremd = mitHtml("""<img src="https://tracker.example/p.gif">""")
        zeigen(nachricht("n1", fremd), nachricht("n2", fremd))
        bilder.erlauben("n2")
        compose.onAllNodesWithText("Bilder laden").assertCountEquals(1)
        val (erste, zweite) = blaetter().map { it.quelltext() }
        assertTrue(erste, erste.contains("img-src data: https://cid.rustymail.invalid;"))
        assertTrue(zweite, zweite.contains("img-src https: http: data:"))
    }

    /**
     * Läge das Blatt unter `https`, verwürfe die WebView ein `http`-Bild, ohne
     * die Wand zu fragen (#1934). Robolectric kennt diese Sperre nicht; geprüft
     * wird deshalb, dass sie nicht greifen kann und trotzdem zu bleibt.
     */
    @Test
    fun ein_http_bild_ist_auf_dem_blatt_kein_gemischter_inhalt() {
        zeigen(nachricht("n1", mitHtml("""<img src="http://bilder.example/p.png">""")))
        bilder.erlauben("n1")
        val blatt = blaetter().single()
        assertEquals("http", Uri.parse(shadowOf(blatt).lastLoadedUrl).scheme)
        assertEquals(WebSettings.MIXED_CONTENT_NEVER_ALLOW, blatt.settings.mixedContentMode)
        assertTrue(blatt.settings.blockNetworkLoads)
        val bild = "http://bilder.example/p.png"
        blatt.wand().shouldInterceptRequest(null, WandTest.anfrage(bild))
        assertEquals(listOf("n1" to bild), gefragt)
    }

    private fun fremdeMail(
        freigabe: RemoteContentPermission,
        erlaubt: Boolean,
    ) {
        bilder.stand.value = mapOf("n1" to RemoteContentState("n1", "shop@beispiel.example", freigabe))
        if (erlaubt) bilder.erlauben("n1")
        zeigen(nachricht("n1", mitHtml("""<img src="https://tracker.example/p.gif">""")))
    }

    @Test
    fun neben_bilder_laden_steht_immer_von_diesem_absender() {
        fremdeMail(RemoteContentPermission.NOT_ALLOWED, erlaubt = false)
        compose.onNodeWithText("Bilder laden").assertExists()
        openPanel()
        compose.onAllNodesWithText("Bilder laden").assertCountEquals(1)
        compose.onNodeWithText("Immer laden").assertExists()
        compose.onNodeWithContentDescription("Immer von shop@beispiel.example laden").performScrollTo().performClick()
        assertEquals(listOf("shop@beispiel.example" to true), freigegeben)
    }

    @Test
    fun die_freigabe_laesst_sich_an_der_mail_zuruecknehmen() {
        fremdeMail(RemoteContentPermission.ALLOWED, erlaubt = true)
        compose.onNodeWithText("Bilder laden").assertDoesNotExist()
        // It says nothing on its own, it is a choice in the panel.
        compose.onNodeWithText("Nicht mehr automatisch laden").assertDoesNotExist()
        openPanel()
        compose.onNodeWithText("Nicht mehr automatisch laden").performScrollTo().performClick()
        assertEquals(listOf("shop@beispiel.example" to false), freigegeben)
    }

    @Test
    fun ein_nicht_bestaetigter_absender_wird_genannt_und_bleibt_ohne_bilder() {
        fremdeMail(RemoteContentPermission.UNVERIFIED, erlaubt = false)
        // The narrow line names it; tapping it opens the panel, which names the address.
        compose.onNodeWithText("Absender nicht bestätigt").performScrollTo().performClick()
        compose.onNodeWithText("Vom Mailserver nicht bestätigt: shop@beispiel.example").assertExists()
        compose.onNodeWithText("Immer laden").assertDoesNotExist()
        compose.onNodeWithText("Bilder laden").performScrollTo().performClick()
        assertEquals(setOf("n1"), bilder.erlaubt.value)
    }

    /** #12053: Each choice was a row of its own, 48 dp high; now small buttons, close together. */
    @Test
    @Config(qualifiers = "+w411dp-h914dp")
    @GraphicsMode(GraphicsMode.Mode.NATIVE) // real widths of the texts
    fun the_open_panel_is_one_line_and_rows_of_small_buttons() {
        bilder.stand.value =
            mapOf("n1" to RemoteContentState("n1", "shop@beispiel.example", RemoteContentPermission.ALLOWED))
        bilder.erlauben("n1")
        val fold = QuoteFold(null, 0u, "<p>kurz</p>", "Lena Sommer · Werkstatt")
        zeigen(nachricht("n1", mitHtml("""<img src="https://tracker.example/p.gif">""")).copy(quoteFold = fold))
        openPanel()
        val note = compose.onNodeWithText("Bilder von shop@beispiel.example laden automatisch.").getBoundsInRoot()
        val chips =
            listOf("Nicht mehr automatisch laden", "Ganze Signatur", "Schlichte Ansicht")
                .map { compose.onNodeWithText(it).assertIsDisplayed().getBoundsInRoot() }
        chips.forEach { assertTrue("${it.height}", it.height <= 36.dp) }
        val rows = chips.map { it.top }.distinct()
        assertEquals("three buttons in two rows", 2, rows.size)
        assertTrue("${rows[1] - rows[0]}", rows[1] - rows[0] <= 44.dp)
        assertTrue("${rows[0] - note.bottom}", rows[0] - note.bottom <= 8.dp)
        // The second reason would be a second line.
        compose.onNodeWithText("Signatur wie zuvor", substring = true).assertDoesNotExist()
    }

    /** #12048: The mail begins below one short header, whatever there is to choose about it. */
    @Test
    @Config(qualifiers = "+w411dp-h914dp")
    fun images_and_folds_take_no_room_above_the_mail() {
        fremdeMail(RemoteContentPermission.ALLOWED, erlaubt = true)
        val recipients = compose.onNodeWithText("an abgleich@localhost").fetchSemanticsNode().boundsInRoot

        // Within the Compose root, like the header: the window adds the status bar.
        fun sheet(): Int {
            val sheet = blaetter().single()
            val root = generateSequence(sheet.parent) { it.parent }.first { it is ComposeView } as ComposeView
            return Rect().also { root.offsetDescendantRectToMyCoords(sheet, it) }.top
        }
        val before = sheet()
        val gap = (before - recipients.bottom) / compose.density.density
        assertTrue("$gap dp between header and mail", gap in 0f..HEADER_PADDING)
        openPanel()
        assertTrue("the panel takes its room when open", sheet() > before)
        openPanel()
        assertEquals(before, sheet())
    }

    /** #2070: Without a button beside it the time stood 4 dp from the edge; now as far as the collapsed rows. */
    @Test
    fun the_time_beside_the_sender_keeps_its_distance_from_the_edge() {
        val first = nachricht("n1", Body.Text("Guten Tag"))
        val second = nachricht("n2", Body.Text("Danke")).copy(sentAt = first.sentAt + TEN_MINUTES)
        zeigen(first, second)
        compose.onNodeWithContentDescription("Anzeige").assertDoesNotExist()
        val edge = compose.onRoot().getBoundsInRoot().right
        val time = compose.onNodeWithText(timeOf(second), useUnmergedTree = true).getBoundsInRoot()
        assertEquals(16f, (edge - time.right).value, 0.5f)
    }

    /** #2070: With the button the header keeps its 4 dp, the icon inside the button makes the rest. */
    @Test
    fun beside_the_button_the_header_stays_as_it_was() {
        val fold = QuoteFold(null, 0u, "<p>kurz</p>", "Lena Sommer · Werkstatt")
        val first = nachricht("n1", Body.Text("Guten Tag"))
        val second =
            nachricht("n2", Body.Text("Danke")).copy(sentAt = first.sentAt + TEN_MINUTES, quoteFold = fold)
        zeigen(first, second)
        val edge = compose.onRoot().getBoundsInRoot().right
        val button = compose.onNodeWithContentDescription("Anzeige").getBoundsInRoot()
        val time = compose.onNodeWithText(timeOf(second), useUnmergedTree = true).getBoundsInRoot()
        assertEquals(4f, (edge - button.right).value, 0.5f)
        assertEquals(button.left.value, time.right.value, 0.5f)
    }

    private fun timeOf(message: MessageInfo) =
        DateTimeFormatter.ofPattern("HH:mm").format(Instant.ofEpochMilli(message.sentAt).atZone(ZoneId.systemDefault()))

    /** Jedes Blatt fragt für seine eigene Nachricht: Gleiche `cid:` in zwei Mails sind zwei Bilder. */
    @Test
    fun jedes_blatt_fragt_fuer_seine_nachricht() {
        zeigen(nachricht("n1", mitHtml("<p>a</p>")), nachricht("n2", mitHtml("<p>b</p>")))
        val bild = "https://cid.rustymail.invalid/logo"
        blaetter().forEach { it.wand().shouldInterceptRequest(null, WandTest.anfrage(bild)) }
        assertEquals(listOf("n1" to bild, "n2" to bild), gefragt)
    }

    /** Nach dem Vergrössern verschiebt die WebView ihren Inhalt: quer darf sie, senkrecht rollt das Gespräch. */
    @Test
    fun das_blatt_rollt_quer_aber_nie_senkrecht() {
        zeigen(nachricht("n1", mitHtml("<h1>Werkstattbrief</h1>")))
        val blatt = blaetter().single()
        compose.runOnIdle { blatt.scrollTo(30, 50) }
        compose.runOnIdle { assertEquals(30 to 0, blatt.scrollX to blatt.scrollY) }
    }

    /** Android darf den Zeichenprozess jederzeit beenden: neues Blatt, beim dritten Mal die schlichte Ansicht. */
    @Test
    fun stirbt_der_zeichenprozess_kommt_ein_neues_blatt_und_zuletzt_die_schlichte_ansicht() {
        zeigen(nachricht("n1", mitHtml("<h1>Werkstattbrief</h1>")))
        val erstes = blaetter().single()
        compose.runOnIdle { assertTrue(erstes.webViewClient.onRenderProcessGone(erstes, null)) }
        val zweites = blaetter().single()
        assertNotSame(erstes, zweites)
        assertTrue(zweites.quelltext().contains("<h1>Werkstattbrief</h1>"))
        compose.runOnIdle { zweites.webViewClient.onRenderProcessGone(zweites, null) }
        val drittes = blaetter().single()
        compose.runOnIdle { drittes.webViewClient.onRenderProcessGone(drittes, null) }
        assertEquals(0, blaetter().size)
        compose.onNodeWithText("Liebe Leserin").assertExists()
    }
}

/** Below the last line of the header, in dp. */
private const val HEADER_PADDING = 10f

// Two messages of one day in any zone: the second has its time beside the name.
private const val TEN_MINUTES = 600_000L
