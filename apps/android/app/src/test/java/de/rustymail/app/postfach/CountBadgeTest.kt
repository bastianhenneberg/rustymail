package de.rustymail.app.postfach

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import de.rustymail.app.zeile
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class CountBadgeTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test
    fun a_conversation_shows_its_count_as_a_badge() {
        compose.setContent { Zeile(zeile("a").copy(count = 3u), entwurf = false, touch = RowTouch({}, null, {})) }
        compose.onNodeWithContentDescription("3 Nachrichten").assertIsDisplayed()
        compose.onNodeWithText("3").assertIsDisplayed()
    }

    /** Counter-check: a single message carries no number. */
    @Test
    fun a_single_message_has_no_badge() {
        compose.setContent { Zeile(zeile("a").copy(count = 1u), entwurf = false, touch = RowTouch({}, null, {})) }
        compose.onAllNodesWithText("1").assertCountEquals(0)
    }
}
