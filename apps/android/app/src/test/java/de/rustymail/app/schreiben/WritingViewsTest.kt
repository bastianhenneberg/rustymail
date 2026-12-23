package de.rustymail.app.schreiben

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.text.style.TextDecoration
import de.rustymail.app.SchreibhilfeAttrappe
import de.rustymail.app.absatz
import de.rustymail.app.lesen.Summary
import de.rustymail.core.ComposeDocument
import de.rustymail.core.ComposeKind
import de.rustymail.core.DiffKind
import de.rustymail.core.DiffPiece
import de.rustymail.core.DraftContent
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.lang.reflect.Proxy

@RunWith(RobolectricTestRunner::class)
class WritingViewsTest {
    @get:Rule val compose = createComposeRule()

    private val called = mutableListOf<String>()
    private val actions =
        Proxy.newProxyInstance(javaClass.classLoader, arrayOf(SchreibenAktionen::class.java)) { _, method, args ->
            called += listOfNotNull(method.name, args?.firstOrNull()).joinToString(" ")
            null
        } as SchreibenAktionen

    private val preview =
        WritingPanel.Preview(
            rephrased = false,
            origin = "von Claude",
            old = "wircklich",
            new = "wirklich",
            pieces = listOf(DiffPiece(DiffKind.REMOVED, "wircklich"), DiffPiece(DiffKind.ADDED, "wirklich")),
            lost = 2,
            selection = null,
        )

    private fun draft(text: String) =
        DraftContent("k1", ComposeKind.NEW, null, "", "", "", "Plan", text, withSignature = false, document = null)

    @Test
    fun the_preview_warns_and_offers_both_ways() {
        compose.setContent { WritingPanelBody(preview, actions) }
        compose.onNodeWithText("An 2 Stellen geht Formatierung verloren.").assertExists()
        compose.onNodeWithText("Vorschlag von Claude · bitte prüfen").assertExists()
        compose.onNodeWithText("Übernehmen").performClick()
        compose.onNodeWithText("Verwerfen").performClick()
        assertEquals(listOf("adoptRevision", "closeWriting"), called)
    }

    @Test
    fun rephrased_stands_as_old_and_new() {
        compose.setContent { WritingPanelBody(preview.copy(rephrased = true, lost = 0), actions) }
        compose.onNodeWithText("Bisher").assertExists()
        compose.onNodeWithText("Neu").assertExists()
        compose.onNodeWithText("wircklich").assertExists()
    }

    @Test
    fun without_consent_the_way_to_the_settings() {
        val hint = WritingPanel.Trouble(Summary.Hint("Nicht eingeschaltet."))
        compose.setContent { WritingPanelBody(hint, actions) }
        compose.onNodeWithText("Zu den Einstellungen").performClick()
        assertEquals(listOf("assistantSettings"), called)
    }

    @Test
    fun removed_and_added_differ_by_more_than_colour() {
        val styles = compared(preview.pieces, Color.Red, Color.Green).spanStyles.map { it.item.textDecoration }
        assertEquals(listOf(TextDecoration.LineThrough, TextDecoration.Underline), styles)
    }

    /** „Nur Text“ has no toolbar; the form's menu has the entries. */
    @Test
    fun plain_text_reaches_the_assistant_by_the_menu() {
        compose.setContent {
            SchreibenScreen(SchreibenZustand(inhalt = draft("Hallo")), actions, WritingState(available = true))
        }
        compose.onNodeWithContentDescription("Mehr").performClick()
        compose.onNodeWithText("förmlicher").performClick()
        assertEquals(listOf("rephrase MORE_FORMAL"), called)
    }

    /** Counter-check: without a source nothing offers it. */
    @Test
    fun without_a_source_the_menu_has_no_entries() {
        compose.setContent { SchreibenScreen(SchreibenZustand(inhalt = draft("Hallo")), actions) }
        compose.onNodeWithContentDescription("Mehr").performClick()
        compose.onNodeWithText("Nur Text").assertExists()
        compose.onNodeWithText("Rechtschreibung").assertDoesNotExist()
    }

    @Test
    fun a_suggested_reply_names_its_gaps() {
        val text = "Gern am [Datum]."
        val state = SchreibenZustand(inhalt = draft(text), suggestedBy = "von Claude", plainGaps = listOf(8..14))
        compose.setContent { SchreibenScreen(state, actions) }
        compose.onNodeWithText("1 Lücke ausfüllen: [Datum]").assertExists()
        compose.onNodeWithContentDescription("Schließen").performClick()
        assertEquals(listOf("closeSuggestionLabel"), called)
    }

    @Test
    fun plain_text_changes_only_in_the_revised_lines() {
        val hilfe = SchreibhilfeAttrappe()
        val text = listOf("Halo  ", "", "> Zitat [Ort]", "[Datum]").joinToString("\n")
        val blocks = hilfe.ausText(text).blocks.toMutableList()
        blocks[0] = absatz("Hallo")
        assertEquals(text.replace("Halo  ", "Hallo"), revisedPlainText(text, ComposeDocument(blocks), hilfe))
        assertEquals(listOf("[Datum]"), plainGaps(text, hilfe).map { text.substring(it) })
    }
}
