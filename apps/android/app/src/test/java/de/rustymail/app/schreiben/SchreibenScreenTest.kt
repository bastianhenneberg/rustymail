package de.rustymail.app.schreiben

import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import de.rustymail.core.AttachmentInfo
import de.rustymail.core.ComposeKind
import de.rustymail.core.DraftContent
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.lang.reflect.Proxy

@RunWith(RobolectricTestRunner::class)
class SchreibenScreenTest {
    @get:Rule val compose = createComposeRule()

    private val gerufen = mutableListOf<String>()
    private val aktionen =
        Proxy.newProxyInstance(javaClass.classLoader, arrayOf(SchreibenAktionen::class.java)) { _, methode, _ ->
            gerufen += methode.name
            null
        } as SchreibenAktionen

    @Test
    fun eine_meldung_hat_ein_x() {
        compose.setContent { SchreibenScreen(SchreibenZustand(meldung = "Nicht gesichert"), aktionen) }
        compose.onNodeWithText("Nicht gesichert").assertExists()
        // Material's own text, in German as the tests run (robolectric.properties).
        compose.onNodeWithContentDescription("Schließen").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Nicht gesichert").assertDoesNotExist()
        assertEquals(listOf("meldungGezeigt"), gerufen)
    }

    /** Attached files stand below the subject; the cross removes one. */
    @Test
    fun attachments_are_shown_and_can_be_removed() {
        val inhalt =
            DraftContent(
                "k1",
                ComposeKind.NEW,
                null,
                "",
                "",
                "",
                "Plan",
                "Anbei",
                withSignature = false,
                document = null,
            )
        val anhang = AttachmentInfo("e1/0", "plan.pdf", "application/pdf", 2048u, inline = false, contentId = null)
        compose.setContent {
            SchreibenScreen(SchreibenZustand(inhalt = inhalt, attachments = listOf(anhang)), aktionen)
        }
        compose.onNodeWithText("plan.pdf · 2 KB").assertExists()
        compose.onNodeWithContentDescription("Anhängen").assertExists()
        compose.onNodeWithContentDescription("plan.pdf entfernen").performClick()
        assertEquals(listOf("removeAttachment"), gerufen)
    }
}
