package de.rustymail.app.postfach

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import de.rustymail.app.kern.AreaFilter
import de.rustymail.app.konto
import de.rustymail.app.ordner
import de.rustymail.core.AccountArea
import de.rustymail.core.FolderRole
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** The three buttons at the top of the drawer (#12120). */
@RunWith(RobolectricTestRunner::class)
class AreaSwitchScreenTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val done = mutableListOf<String>()
    private val state =
        PostfachZustand(
            konten = listOf(konto("home"), konto("work").copy(area = AccountArea.BUSINESS)),
            kontoId = "home",
            ordner = (1..40).map { ordner("Projekt $it", FolderRole.OTHER, konto = "home") },
            ordnerId = "home/Projekt 1",
            laedt = false,
        )

    private fun openDrawer(state: PostfachZustand) {
        compose.setContent { PostfachScreen(state, recordedActions(done)) }
        compose.onNodeWithContentDescription("Ordner").performClick()
    }

    @Test
    fun the_switch_stays_in_sight_and_the_drawer_open() {
        openDrawer(state)
        compose.onNodeWithText("Alle").assertIsSelected()
        compose.onNodeWithText("Privat").assertIsNotSelected()
        compose.onNodeWithText("Projekt 40").performScrollTo()
        compose.onNodeWithText("Geschäftlich").assertIsDisplayed().performClick()
        assertEquals(listOf("chooseArea BUSINESS"), done)
        compose.onNodeWithText("Privat").assertIsDisplayed()
    }

    @Test
    fun the_drawer_lists_only_the_accounts_of_the_area() {
        openDrawer(state.copy(area = AreaFilter.PRIVATE))
        compose.onNodeWithText("Privat").assertIsSelected()
        compose.onNodeWithText("home@localhost").assertIsDisplayed()
        compose.onAllNodesWithText("work@localhost").assertCountEquals(0)
    }

    /** A notification opened the only account, and it is hidden: its mails are there, the list of accounts is empty. */
    @Test
    fun the_drawer_says_so_while_a_hidden_account_is_open() {
        openDrawer(state.copy(konten = listOf(konto("home")), area = AreaFilter.BUSINESS))
        compose.onNodeWithText("Kein Konto in diesem Bereich.").assertIsDisplayed()
        compose.onNodeWithText("Projekt 2").assertExists()
    }

    /** Once in the drawer, once where the mails would be; nothing to write or search with. */
    @Test
    fun an_empty_area_says_so() {
        openDrawer(
            PostfachZustand(konten = listOf(konto("home")), area = AreaFilter.BUSINESS, laedt = false),
        )
        compose.onAllNodesWithText("Kein Konto in diesem Bereich.").assertCountEquals(2)
        compose.onNodeWithContentDescription("Suchen").assertIsNotEnabled()
        compose.onAllNodesWithText("Schreiben").assertCountEquals(0)
    }
}
