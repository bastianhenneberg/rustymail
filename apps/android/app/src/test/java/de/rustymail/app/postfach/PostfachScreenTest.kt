package de.rustymail.app.postfach

import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import de.rustymail.app.konto
import de.rustymail.app.ordner
import de.rustymail.app.zeile
import de.rustymail.kern.Ordnerrolle
import de.rustymail.kern.ThreadZeile
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class PostfachScreenTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val geoeffnet = mutableListOf<String>()
    private val gewaehlt = mutableListOf<String>()

    private val aktionen =
        object : PostfachAktionen {
            override fun kontoWaehlen(kontoId: String) = Unit

            override fun ordnerWaehlen(ordnerId: String) {
                gewaehlt += ordnerId
            }

            override fun aktualisieren() = Unit

            override fun mehr() = Unit

            override fun oeffnen(zeile: ThreadZeile) {
                geoeffnet += zeile.threadId
            }

            override fun schreiben() = Unit

            override fun suchen() = Unit

            override fun kontoHinzufuegen() = Unit

            override fun meldungGezeigt() = Unit
        }

    private val zustand =
        PostfachZustand(
            konten = listOf(konto()),
            kontoId = "k1",
            ordner = listOf(ordner("INBOX", Ordnerrolle.EINGANG, ungelesen = 7u), ordner("Sent", Ordnerrolle.GESENDET)),
            ordnerId = "k1/INBOX",
            zeilen =
                listOf(
                    zeile("a", betreff = "Treffen am Donnerstag", ungelesen = true),
                    zeile("b", betreff = "Alt"),
                ),
            laedt = false,
        )

    @Test
    fun die_liste_zeigt_die_gespraeche_und_oeffnet_beim_antippen() {
        compose.setContent { PostfachScreen(zustand, aktionen) }
        compose.onNodeWithText("Treffen am Donnerstag").performClick()
        assertEquals(listOf("a"), geoeffnet)
    }

    @Test
    fun die_schublade_zeigt_die_ordner_mit_ungelesenen() {
        compose.setContent { PostfachScreen(zustand, aktionen) }
        compose.onNodeWithContentDescription("Ordner").performClick()
        compose.onNodeWithText("7").assertExists()
        compose.onNodeWithText("Sent").performClick()
        assertEquals(listOf("k1/Sent"), gewaehlt)
    }

    @Test
    fun zurueck_schliesst_erst_die_schublade() {
        compose.setContent { PostfachScreen(zustand, aktionen) }
        val zurueck = compose.activity.onBackPressedDispatcher
        compose.onNodeWithContentDescription("Ordner").performClick()
        compose.waitForIdle()
        // Offen hält die Schublade Zurück fest, statt die App gehen zu lassen …
        assertTrue(compose.runOnUiThread { zurueck.hasEnabledCallbacks() })
        compose.runOnUiThread { zurueck.onBackPressed() }
        compose.waitForIdle()
        // … und gibt es frei, sobald sie zu ist: Das nächste Zurück verlässt die App.
        assertFalse(compose.runOnUiThread { zurueck.hasEnabledCallbacks() })
    }

    @Test
    fun neue_post_oben_bleibt_sichtbar_wenn_die_liste_oben_steht() {
        // Genug Zeilen, dass die Liste über den Schirm reicht.
        val alte = (1..30).map { zeile("t$it", betreff = "Alt $it") }
        var stand by mutableStateOf(zustand.copy(zeilen = alte))
        compose.setContent { PostfachScreen(stand, aktionen) }
        compose.onNodeWithText("Alt 1").assertIsDisplayed()
        stand = stand.copy(zeilen = listOf(zeile("neu", betreff = "Gerade gekommen")) + alte)
        compose.onNodeWithText("Gerade gekommen").assertIsDisplayed()
    }
}
