package de.rustymail.app.postfach

import androidx.activity.ComponentActivity
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.compose.ui.test.swipeUp
import de.rustymail.app.konto
import de.rustymail.app.ordner
import de.rustymail.app.zeile
import de.rustymail.core.FolderRole
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** Swiping a row of the mail list, on the whole screen (#12053). */
@RunWith(RobolectricTestRunner::class)
class SwipeRowTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val done = mutableListOf<String>()
    private val actions = recordedActions(done)

    private val state =
        PostfachZustand(
            konten = listOf(konto()),
            kontoId = "k1",
            ordner = listOf(ordner("INBOX", FolderRole.INBOX)),
            ordnerId = "k1/INBOX",
            zeilen =
                listOf(
                    zeile("a", betreff = "Treffen am Donnerstag", ungelesen = true),
                    zeile("b", betreff = "Alt"),
                ),
            laedt = false,
        )

    /** Sideways on the row with this subject, slowly: the distance decides, not the speed. */
    private fun swipeRow(
        subject: String,
        by: Float,
        millis: Long = 1_000,
    ) {
        compose.onNodeWithText(subject).performTouchInput {
            val from = if (by > 0) centerLeft else centerRight
            swipe(from, from + Offset(by, 0f), millis)
        }
        compose.waitForIdle()
    }

    private fun nothingDone() = assertEquals(emptyList<String>(), done)

    /** #12053: as on iOS, the buttons stay until one is tapped. */
    @Test
    fun a_short_swipe_to_the_right_offers_archive_and_seen() {
        compose.setContent { PostfachScreen(state, actions) }
        swipeRow("Alt", 120f)
        nothingDone()
        compose.onNodeWithText("Archivieren").assertIsDisplayed()
        compose.onNodeWithText("Als ungelesen markieren").assertIsDisplayed().performClick()
        compose.waitForIdle()
        assertEquals(listOf("setSeen [b] false"), done)
        compose.onNodeWithText("Archivieren").assertDoesNotExist()

        swipeRow("Alt", 120f)
        compose.onNodeWithText("Archivieren").performClick()
        assertEquals("wegraeumen [b] ARCHIV", done.last())
    }

    @Test
    fun a_short_swipe_to_the_left_offers_delete_and_flag() {
        compose.setContent { PostfachScreen(state, actions) }
        swipeRow("Alt", -120f)
        nothingDone()
        compose.onNodeWithText("Löschen").assertIsDisplayed()
        compose.onNodeWithText("Markieren").assertIsDisplayed().performClick()
        compose.waitForIdle()
        assertEquals(listOf("setFlagged [b] true"), done)
        compose.onNodeWithText("Löschen").assertDoesNotExist()

        swipeRow("Alt", -120f)
        compose.onNodeWithText("Löschen").performClick()
        assertEquals("wegraeumen [b] PAPIERKORB", done.last())
    }

    @Test
    fun an_unread_flagged_row_offers_the_reverse() {
        val row = zeile("a", betreff = "Beides", ungelesen = true).copy(flagged = true)
        compose.setContent { PostfachScreen(state.copy(zeilen = listOf(row)), actions) }
        swipeRow("Beides", 120f)
        compose.onNodeWithText("Als gelesen markieren").performClick()
        compose.waitForIdle()
        swipeRow("Beides", -120f)
        compose.onNodeWithText("Markierung entfernen").performClick()
        assertEquals(listOf("setSeen [a] true", "setFlagged [a] false"), done)
    }

    @Test
    fun a_long_swipe_acts_at_once_in_both_directions() {
        compose.setContent { PostfachScreen(state, actions) }
        swipeRow("Alt", 235f)
        swipeRow("Treffen am Donnerstag", -235f)
        assertEquals(listOf("wegraeumen [b] ARCHIV", "wegraeumen [a] PAPIERKORB"), done)
    }

    /** Speed alone never archives or deletes. */
    @Test
    fun a_quick_flick_only_opens_the_buttons() {
        compose.setContent { PostfachScreen(state, actions) }
        swipeRow("Alt", -90f, millis = 60)
        nothingDone()
        compose.onNodeWithText("Löschen").assertIsDisplayed()
    }

    @Test
    fun a_tap_puts_the_buttons_away_and_only_one_row_shows_them() {
        compose.setContent { PostfachScreen(state, actions) }
        swipeRow("Alt", 120f)
        swipeRow("Treffen am Donnerstag", -120f)
        compose.onNodeWithText("Archivieren").assertDoesNotExist()
        compose.onNodeWithText("Löschen").assertIsDisplayed()
        compose.onNodeWithText("Alt").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Löschen").assertDoesNotExist()
        nothingDone()
        compose.onNodeWithText("Alt").performClick()
        assertEquals("oeffnen", done.single().substringBefore(' '))
    }

    /** Swiping an open row shut must not run on into the buttons of the other side. */
    @Test
    fun swiping_back_far_only_closes() {
        compose.setContent { PostfachScreen(state, actions) }
        swipeRow("Alt", 120f)
        // The row stands to the right now; the swipe begins on it and leaves the screen.
        compose.onNodeWithText("Alt").performTouchInput { swipe(center, center - Offset(300f, 0f), 1_000) }
        compose.waitForIdle()
        nothingDone()
        compose.onNodeWithText("Archivieren").assertDoesNotExist()
        compose.onNodeWithText("Löschen").assertDoesNotExist()
    }

    /** Seen on the emulator: the row had a fraction of a pixel left to go and took no swipe to the other side. */
    @Test
    fun a_row_that_is_still_closing_opens_to_the_other_side() {
        compose.setContent { PostfachScreen(state, actions) }
        swipeRow("Alt", 120f)
        compose.mainClock.autoAdvance = false
        compose.onNodeWithText("Alt").performClick()
        compose.mainClock.advanceTimeBy(50)
        compose.onNodeWithText("Archivieren").assertExists()
        compose.onNodeWithText("Alt").performTouchInput {
            swipe(center, center - Offset(200f, 0f), 200)
        }
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        nothingDone()
        compose.onNodeWithText("Löschen").assertIsDisplayed()
    }

    @Test
    fun scrolling_puts_the_buttons_away() {
        val many = (1..30).map { zeile("t$it", betreff = "Mail $it") }
        compose.setContent { PostfachScreen(state.copy(zeilen = many), actions) }
        swipeRow("Mail 2", 120f)
        compose.onNodeWithText("Archivieren").assertIsDisplayed()
        compose.onNode(hasScrollToIndexAction()).performTouchInput { swipeUp(centerY, centerY - 60f) }
        compose.waitForIdle()
        compose.onNodeWithText("Archivieren").assertDoesNotExist()
        nothingDone()
    }

    private fun showDrafts() {
        val drafts = ordner("Drafts", FolderRole.DRAFTS)
        compose.setContent { PostfachScreen(state.copy(ordner = listOf(drafts), ordnerId = drafts.id), actions) }
    }

    /** A draft has no archive and no flags (#12070). */
    @Test
    fun a_draft_offers_only_discard_and_only_to_the_left() {
        showDrafts()
        compose.onNodeWithText("Alt").performTouchInput { swipe(centerLeft, centerLeft + Offset(235f, 0f), 1_000) }
        compose.waitForIdle()
        nothingDone()
        compose.onNodeWithText("Archivieren").assertDoesNotExist()
        compose.onNodeWithText("Entwurf verwerfen?").assertDoesNotExist()

        swipeRow("Alt", -60f)
        compose.onNodeWithText("Löschen").assertDoesNotExist()
        compose.onNodeWithText("Markieren").assertDoesNotExist()
        compose.onNodeWithText("Verwerfen").assertIsDisplayed().performClick()
        compose.waitForIdle()
        nothingDone()
        compose.onNodeWithText("Entwurf verwerfen?").assertIsDisplayed()
    }

    /** Discarding a draft cannot be undone: even the long swipe asks first, as on iOS (#12070). */
    @Test
    fun a_long_swipe_discards_a_draft_only_after_the_question() {
        showDrafts()
        swipeRow("Alt", -235f)
        nothingDone()
        compose.onNodeWithText("Entwurf verwerfen?").assertIsDisplayed()
        compose.onNodeWithText("Verworfene Entwürfe sind weg, auch beim Server.").assertIsDisplayed()
        compose.onNodeWithText("Abbrechen").performClick()
        compose.waitForIdle()
        nothingDone()
        compose.onNodeWithText("Entwurf verwerfen?").assertDoesNotExist()
        // The row is back in its place, its button gone.
        compose.onNodeWithText("Alt").assertIsDisplayed()
        compose.onNodeWithText("Verwerfen").assertDoesNotExist()

        swipeRow("Alt", -235f)
        compose.onNodeWithText("Verwerfen").performClick()
        compose.waitForIdle()
        assertEquals(listOf("entwuerfeVerwerfen [b]"), done)
    }
}
