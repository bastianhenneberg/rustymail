package de.rustymail.app.schreiben

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertHeightIsEqualTo
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.rustymail.app.absatz
import de.rustymail.app.schreiben.editor.Schreibeditor
import de.rustymail.kern.Blockart
import de.rustymail.kern.Schreibdokument
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

/** Man sieht, wohin der Nachrichtentext kommt (#11622) — gezeichnet, also NATIVE. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class NachrichtenfeldTest {
    @get:Rule val compose = createComposeRule()

    private val ruhig = Color(0xFF00FF00)
    private val betont = Color(0xFFFF0000)

    private fun leererEditor() = Schreibeditor(Schreibdokument(listOf(absatz(""))))

    private fun zeigen(editor: Schreibeditor) =
        compose.setContent {
            MaterialTheme(lightColorScheme(primary = betont, outline = ruhig)) {
                Box(Modifier.size(300.dp).testTag("Feld"), propagateMinConstraints = true) {
                    Nachrichtenfeld(editor, beiHtml = {})
                }
            }
        }

    /** Die Farbe der Kante in der Mitte der linken und der unteren Seite. */
    private fun kante(): Set<Color> {
        compose.waitForIdle()
        val bild = compose.onNodeWithTag("Feld").captureToImage().toPixelMap()
        return setOf(bild[0, bild.height / 2], bild[bild.width / 2, bild.height - 1])
    }

    @Test
    fun leer_hat_das_feld_rahmen_und_hinweis_mit_fokus_in_der_akzentfarbe() {
        zeigen(leererEditor())
        compose.onNodeWithText("Nachricht").assertExists()
        assertEquals(setOf(ruhig), kante())
        // Ein Tipp weit unter die erste Zeile gehört auch zum Feld.
        compose.onNodeWithTag("Feld").performTouchInput { click(bottomCenter.copy(y = bottom - 20f)) }
        assertEquals(setOf(betont), kante())
    }

    @Test
    fun der_hinweis_geht_mit_dem_ersten_zeichen() {
        zeigen(leererEditor())
        compose.onNodeWithContentDescription("Nachricht").performTextInput("H")
        compose.onNodeWithText("Nachricht").assertDoesNotExist()
        assertEquals("der Rahmen bleibt", 1, kante().size)
    }

    @Test
    fun ein_leerer_listenpunkt_ist_kein_leeres_feld() {
        val editor = leererEditor()
        assertTrue(editor.istUnberuehrt())
        val punkt = absatz("").copy(art = Blockart.Aufzaehlung(0u))
        assertFalse(Schreibeditor(Schreibdokument(listOf(punkt))).istUnberuehrt())
        assertFalse(Schreibeditor(Schreibdokument(listOf(absatz(""), absatz("")))).istUnberuehrt())
    }

    private fun maske(
        hoehe: Dp,
        text: Dp,
    ) = compose.setContent {
        Box(Modifier.height(hoehe), propagateMinConstraints = true) {
            Nachrichtfuellend(
                Modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
                oben = { Box(Modifier.size(100.dp)) },
                nachricht = {
                    Box(Modifier.testTag("Nachricht"), propagateMinConstraints = true) { Box(Modifier.height(text)) }
                },
                unten = { Box(Modifier.size(50.dp)) },
            )
        }
    }

    @Test
    fun die_nachricht_fuellt_den_platz_bis_unten() {
        maske(hoehe = 460.dp, text = 20.dp)
        compose.onNodeWithTag("Nachricht").assertHeightIsEqualTo(310.dp)
    }

    @Test
    fun ueber_der_tastatur_bleibt_die_mindesthoehe() {
        maske(hoehe = 200.dp, text = 20.dp)
        compose.onNodeWithTag("Nachricht").assertHeightIsEqualTo(240.dp)
    }

    @Test
    fun langer_text_wird_nicht_abgeschnitten() {
        maske(hoehe = 460.dp, text = 900.dp)
        compose.onNodeWithTag("Nachricht").assertHeightIsEqualTo(900.dp)
    }
}
