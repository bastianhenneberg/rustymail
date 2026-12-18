package de.rustymail.app.einstellungen

import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import de.rustymail.app.kern.Modus
import de.rustymail.app.konto
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class EinstellungenScreenTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var stand by mutableStateOf(Meldestand(an = true, erlaubt = true))
    private val gewaehlt = mutableListOf<Boolean>()
    private var erlauben = 0

    private val aktionen =
        object : EinstellungenAktionen {
            override fun konto(kontoId: String) = Unit

            override fun kontoHinzufuegen() = Unit

            override fun darstellung(modus: Modus) = Unit

            override fun benachrichtigungen(an: Boolean) {
                gewaehlt += an
                stand = stand.copy(an = an)
            }

            override fun erlauben() {
                erlauben++
            }

            override fun zurueck() = Unit
        }

    private fun zeigen() =
        compose.setContent {
            EinstellungenScreen(listOf(konto("k1")), Modus.SYSTEM, stand, "1.4.2", aktionen)
        }

    @Test
    fun der_schalter_schaltet_die_benachrichtigungen() {
        zeigen()
        val schalter = compose.onNodeWithText("Bei neuer Post")
        schalter.performScrollTo().assertIsOn()
        schalter.performClick()
        schalter.assertIsOff()
        schalter.performClick()
        assertEquals(listOf(false, true), gewaehlt)
    }

    @Test
    fun die_version_steht_da() {
        zeigen()
        compose.onNodeWithText("Version").performScrollTo().assertExists()
        compose.onNodeWithText("1.4.2").assertExists()
    }

    @Test
    fun ohne_erlaubnis_fuehrt_erlauben_ins_system() {
        stand = Meldestand(an = true, erlaubt = false)
        zeigen()
        compose.onNodeWithText("Erlauben").performScrollTo().performClick()
        assertEquals(1, erlauben)
        // Ausgeschaltet fehlt nichts: kein Hinweis.
        compose.onNodeWithText("Bei neuer Post").performClick()
        compose.onNodeWithText("Erlauben").assertDoesNotExist()
    }
}
