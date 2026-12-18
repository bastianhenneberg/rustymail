package de.rustymail.app.einrichten

import android.content.Intent
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import de.rustymail.kern.Anbieter
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf

@RunWith(RobolectricTestRunner::class)
class EinrichtenScreenTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private var zustand by mutableStateOf(EinrichtenZustand())
    private val gewaehlt = mutableListOf<Anbieter>()
    private val geoeffnet = mutableListOf<Boolean>()
    private var abgebrochen = 0

    private val aktionen =
        object : EinrichtenAktionen {
            override fun aendern(aenderung: (Kontoformular) -> Kontoformular) = Unit

            override fun anlegen() = Unit

            override fun mitAnbieter(anbieter: Anbieter) {
                gewaehlt += anbieter
            }

            override fun browserGeoeffnet(fehlt: Boolean) {
                geoeffnet += fehlt
                zustand = zustand.copy(browserOeffnen = null)
            }

            override fun browserNochEinmal() = Unit

            override fun browserAbbrechen() {
                abgebrochen++
            }

            override val zurueck: (() -> Unit)? = null
        }

    @Test
    fun die_knoepfe_beginnen_die_anmeldung_beim_anbieter() {
        compose.setContent { EinrichtenScreen(zustand, aktionen) }
        compose.onNodeWithText("Mit Microsoft").performClick()
        compose.onNodeWithText("Mit Google").performClick()
        assertEquals(listOf(Anbieter.MICROSOFT, Anbieter.GOOGLE), gewaehlt)
    }

    @Test
    fun ein_fehler_der_browser_anmeldung_steht_gleich_unter_den_knoepfen() {
        zustand = EinrichtenZustand(anbieterMeldung = "Die Anmeldung wurde abgebrochen.")
        compose.setContent { EinrichtenScreen(zustand, aktionen) }
        // Ohne Blättern sichtbar — nach der Rückkehr aus dem Browser steht die Seite oben.
        compose.onNodeWithText("Die Anmeldung wurde abgebrochen.").assertIsDisplayed()
    }

    @Test
    fun die_anmeldeseite_geht_als_custom_tab_auf_und_laesst_sich_abbrechen() {
        zustand = EinrichtenZustand(imBrowser = Anbieter.MICROSOFT, browserOeffnen = "https://anbieter.example/a")
        compose.setContent { EinrichtenScreen(zustand, aktionen) }
        compose.waitForIdle()

        val gestartet = shadowOf(compose.activity).nextStartedActivity
        assertEquals(Intent.ACTION_VIEW, gestartet.action)
        assertEquals("https://anbieter.example/a", gestartet.dataString)
        // Das Extra, an dem ein Browser den Custom Tab erkennt.
        assertEquals(true, gestartet.extras?.containsKey("android.support.customtabs.extra.SESSION"))
        assertEquals(listOf(false), geoeffnet)

        compose.onNodeWithText("Anmeldung bei Microsoft im Browser …").assertExists()
        compose.onNodeWithText("Abbrechen").performClick()
        assertEquals(1, abgebrochen)
    }
}
