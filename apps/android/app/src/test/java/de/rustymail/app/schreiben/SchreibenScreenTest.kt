package de.rustymail.app.schreiben

import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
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
        compose.onNodeWithContentDescription("Dismiss").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Nicht gesichert").assertDoesNotExist()
        assertEquals(listOf("meldungGezeigt"), gerufen)
    }
}
