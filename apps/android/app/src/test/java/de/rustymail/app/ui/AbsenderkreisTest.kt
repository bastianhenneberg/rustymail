package de.rustymail.app.ui

import androidx.compose.foundation.layout.Row
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import de.rustymail.kern.Absenderbild
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class AbsenderkreisTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun die_farbe_des_kerns_wird_deckend() {
        assertEquals(Color(0xFF007CB7), deckend(0x007CB7u))
        assertEquals(Color.White, deckend(0xFFFFFFu))
    }

    /** Sonst läse ein Vorleseprogramm vor jedem Absender erst seine Initialen. */
    @Test
    fun initialen_werden_nicht_vorgelesen() {
        compose.setContent {
            MaterialTheme {
                Row {
                    Absenderkreis(Absenderbild("LS", 0x007CB7u, 0xFFFFFFu))
                    Absenderkreis(null)
                    Absenderkreis(null, gewaehlt = true)
                    Text("Lena Sommer")
                }
            }
        }
        val mitText =
            SemanticsMatcher.keyIsDefined(SemanticsProperties.Text) or
                SemanticsMatcher.keyIsDefined(SemanticsProperties.ContentDescription)
        // Der Name daneben ist die Gegenprobe: Er und nur er ist zu hören.
        compose.onAllNodes(mitText).assertCountEquals(1)
        compose.onNodeWithText("Lena Sommer").assertExists()
    }
}
