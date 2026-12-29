package de.rustymail.app.postfach

import androidx.activity.ComponentActivity
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import de.rustymail.app.konto
import de.rustymail.app.ordner
import de.rustymail.app.zeile
import de.rustymail.core.FolderRole
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** Holding a row and tapping its circle, on the whole screen (#12058). */
@RunWith(RobolectricTestRunner::class)
class RowMenuTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val done = mutableListOf<String>()
    private val actions = recordedActions(done)

    private val spam = ordner("Junk", FolderRole.SPAM)
    private val state =
        PostfachZustand(
            konten = listOf(konto()),
            kontoId = "k1",
            ordner =
                listOf(ordner("INBOX", FolderRole.INBOX), ordner("Kunden", FolderRole.OTHER), spam) +
                    ordner("Drafts", FolderRole.DRAFTS),
            ordnerId = "k1/INBOX",
            spamFolder = spam,
            zeilen =
                listOf(
                    zeile("a", betreff = "Treffen am Donnerstag", ungelesen = true),
                    zeile("b", betreff = "Alt"),
                ),
            laedt = false,
        )

    private fun hold(subject: String) {
        compose.onNodeWithText(subject).performTouchInput { longClick() }
        compose.waitForIdle()
    }

    /** The circle: the row begins with it, its middle 40 dp from the edge. */
    private fun circle(subject: String) =
        compose.onNodeWithText(subject).performTouchInput { click(Offset(40.dp.toPx(), centerY)) }

    /** The entries of iOS' `contextMenu`, in its order. */
    @Test
    fun holding_a_row_opens_the_menu_of_ios() {
        compose.setContent { PostfachScreen(state, actions) }
        hold("Alt")
        assertEquals("holding selects nothing", emptyList<String>(), done)
        val entries =
            listOf(
                "Antworten",
                "Allen antworten",
                "Weiterleiten",
                "Als ungelesen markieren",
                "Markieren",
                "Schlummern",
                "Verschieben nach",
                "Archivieren",
                "Als Spam",
                "Löschen",
            )
        val tops = entries.map { compose.onNodeWithText(it).getUnclippedBoundsInRoot().top }
        assertEquals(tops.sorted(), tops)
        assertEquals(entries.size, tops.distinct().size)
    }

    @Test
    fun every_entry_does_what_it_says_to_this_row() {
        compose.setContent { PostfachScreen(state, actions) }
        val expected =
            mapOf(
                "Antworten" to "answer b REPLY",
                "Allen antworten" to "answer b REPLY_ALL",
                "Weiterleiten" to "answer b FORWARD",
                "Als ungelesen markieren" to "setSeen [b] false",
                "Markieren" to "setFlagged [b] true",
                "Archivieren" to "wegraeumen [b] ARCHIV",
                "Als Spam" to "verschieben [b] k1/Junk",
                "Löschen" to "wegraeumen [b] PAPIERKORB",
            )
        expected.keys.forEach { entry ->
            hold("Alt")
            compose.onNodeWithText(entry).performClick()
            compose.waitForIdle()
            compose.onNodeWithText("Weiterleiten").assertDoesNotExist()
        }
        assertEquals(expected.values.toList(), done)
    }

    @Test
    fun move_and_snooze_go_on_to_their_choice() {
        compose.setContent { PostfachScreen(state, actions) }
        hold("Alt")
        compose.onNodeWithText("Verschieben nach").performClick()
        compose.waitForIdle()
        compose.onNode(hasText("Kunden") and hasAnyAncestor(isDialog())).performClick()
        compose.waitForIdle()
        assertEquals(listOf("verschieben [b] k1/Kunden"), done)
        hold("Alt")
        compose.onNodeWithText("Schlummern").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Datum wählen…").assertIsDisplayed()
    }

    @Test
    fun an_unread_flagged_row_offers_the_reverse_and_spam_no_spam() {
        val row = zeile("a", betreff = "Beides", ungelesen = true).copy(flagged = true)
        compose.setContent { PostfachScreen(state.copy(zeilen = listOf(row), ordnerId = spam.id), actions) }
        hold("Beides")
        compose.onNodeWithText("Als gelesen markieren").assertIsDisplayed()
        compose.onNodeWithText("Markierung entfernen").assertIsDisplayed()
        compose.onNodeWithText("Als Spam").assertDoesNotExist()
    }

    @Test
    fun a_tap_on_the_circle_selects_and_one_beside_it_opens() {
        compose.setContent { PostfachScreen(state, actions) }
        circle("Alt")
        assertEquals(listOf("auswahlWechseln b"), done)
        compose.onNodeWithText("Alt").performClick()
        assertEquals("oeffnen", done.last().substringBefore(' '))
    }

    /** In a selection circle and row do the same, and there is no menu. */
    @Test
    fun in_a_selection_circle_and_row_both_select() {
        compose.setContent { PostfachScreen(state.copy(auswahl = setOf("a")), actions) }
        circle("Alt")
        compose.onNodeWithText("Alt").performClick()
        hold("Alt")
        assertEquals(List(3) { "auswahlWechseln b" }, done)
        compose.onNodeWithText("Weiterleiten").assertDoesNotExist()
    }

    /** As on iOS a draft has no menu; selecting works all the same. */
    @Test
    fun a_draft_has_no_menu_but_a_circle() {
        compose.setContent { PostfachScreen(state.copy(ordnerId = "k1/Drafts"), actions) }
        circle("Alt")
        assertEquals(listOf("auswahlWechseln b"), done)
        hold("Alt")
        compose.onNodeWithText("Weiterleiten").assertDoesNotExist()
    }

    /** The circle itself is silent for a screen reader; the row says what it can do. */
    @Test
    fun a_screen_reader_can_select() {
        compose.setContent { PostfachScreen(state, actions) }
        val select =
            compose
                .onNodeWithText("Alt")
                .fetchSemanticsNode()
                .config[SemanticsActions.CustomActions]
                .single { it.label == "Auswählen" }
        compose.runOnIdle { assertTrue(select.action()) }
        assertEquals(listOf("auswahlWechseln b"), done)
    }
}
