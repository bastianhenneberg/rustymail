package de.rustymail.app.suche

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import de.rustymail.kern.Suchtreffer
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class SucheScreenTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var beimServer = 0

    private val aktionen =
        object : SucheAktionen {
            override fun eingeben(abfrage: String) = Unit

            override fun aufDemServerSuchen() {
                beimServer++
            }

            override fun oeffnen(treffer: Suchtreffer) = Unit

            override fun zurueck() = Unit
        }

    @Test
    fun der_knopf_steht_unter_den_treffern_und_sucht_beim_server() {
        compose.setContent { SucheScreen(SucheZustand(abfrage = "werk"), aktionen) }
        compose.onNodeWithText("Nichts gefunden in der Post auf diesem Gerät.").assertIsDisplayed()
        compose.onNodeWithText("Auch auf dem Server suchen").assertIsDisplayed().performClick()
        assertEquals(1, beimServer)
    }

    @Test
    fun nach_der_serversuche_steht_da_was_sie_ergab() {
        compose.setContent {
            SucheScreen(
                SucheZustand(abfrage = "werk", nurLokal = false, nichtDurchsucht = listOf("k1/Kaputt")),
                aktionen,
            )
        }
        compose.onNodeWithText("Nichts gefunden, auch nicht auf dem Server.").assertIsDisplayed()
        compose.onNodeWithText("Auch auf dem Server gesucht — nicht in Kaputt.").assertIsDisplayed()
        compose.onNodeWithText("Auch auf dem Server suchen").assertDoesNotExist()
    }

    @Test
    fun waehrend_der_serversuche_kein_zweiter_knopf() {
        compose.setContent { SucheScreen(SucheZustand(abfrage = "werk", suchtAufDemServer = true), aktionen) }
        compose.onNodeWithText("Suche auf dem Server …").assertIsDisplayed()
        compose.onNodeWithText("Auch auf dem Server suchen").assertDoesNotExist()
    }
}
