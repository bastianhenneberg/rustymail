package de.rustymail.app.aktualisierung

import android.content.Intent
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf

@RunWith(RobolectricTestRunner::class)
class HinweisTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private val stand = mutableStateOf<Installationsstand>(Installationsstand.Ruht)
    private var darf = true
    private var gestartet = 0
    private var abgebrochen = 0

    private fun zeigen() =
        compose.setContent {
            Aktualisierungshinweis(Fassung(0, 2, 0), stand.value, { darf }, { gestartet++ }, { abgebrochen++ })
        }

    private fun gestarteteSeite(): Intent? = shadowOf(compose.activity).nextStartedActivityForResult?.intent

    private fun zurueck(seite: Intent) {
        compose.runOnUiThread { shadowOf(compose.activity).receiveResult(seite, 0, null) }
        compose.waitForIdle()
    }

    @Test
    fun ein_tipp_startet_ohne_umweg_wenn_die_app_darf() {
        zeigen()
        compose.onNodeWithText("Neue Version 0.2.0").assertIsDisplayed()
        compose.onNodeWithText("Aktualisieren").performClick()
        assertEquals(1, gestartet)
        assertNull(gestarteteSeite())
    }

    @Test
    fun beim_ersten_mal_in_die_einstellung_und_danach_von_selbst_weiter() {
        darf = false
        zeigen()
        compose.onNodeWithText("Aktualisieren").performClick()
        compose.onNodeWithText("Installieren erlauben").assertIsDisplayed()
        assertEquals(0, gestartet)

        compose.onNodeWithText("Zur Einstellung").performClick()
        val seite = checkNotNull(gestarteteSeite())
        assertEquals(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, seite.action)
        assertEquals("package:${compose.activity.packageName}", seite.dataString)

        darf = true
        zurueck(seite)
        assertEquals(1, gestartet)
    }

    @Test
    fun ohne_erlaubnis_zurueck_steht_der_grund_da() {
        darf = false
        zeigen()
        compose.onNodeWithText("Aktualisieren").performClick()
        compose.onNodeWithText("Zur Einstellung").performClick()
        zurueck(checkNotNull(gestarteteSeite()))
        compose.onNodeWithText("RustyMail darf noch keine Apps installieren.").assertIsDisplayed()
        assertEquals(0, gestartet)

        darf = true
        compose.onNodeWithText("Aktualisieren").performClick()
        compose.onNodeWithText("RustyMail darf noch keine Apps installieren.").assertDoesNotExist()
        assertEquals(1, gestartet)
    }

    @Test
    fun zeigt_wie_weit_es_ist_und_laesst_sich_abbrechen() {
        zeigen()
        stand.value = Installationsstand.Laedt(45)
        compose.onNodeWithText("Wird geladen: 45 %").assertIsDisplayed()
        compose.onNodeWithText("Aktualisieren").assertDoesNotExist()
        compose.onNodeWithText("Abbrechen").performClick()
        assertEquals(1, abgebrochen)

        stand.value = Installationsstand.BeiAndroid
        compose.onNodeWithText("Wartet auf deine Bestätigung. RustyMail schließt sich danach.").assertIsDisplayed()
        compose.onNodeWithText("Abbrechen").performClick()
        assertEquals(2, abgebrochen)
    }

    @Test
    fun ein_fehler_steht_da_und_laesst_es_noch_einmal_versuchen() {
        stand.value = Installationsstand.Gescheitert("Der Download ist abgebrochen.")
        zeigen()
        compose.onNodeWithText("Der Download ist abgebrochen.").assertIsDisplayed()
        compose.onNodeWithText("Aktualisieren").performClick()
        assertEquals(1, gestartet)
    }
}
