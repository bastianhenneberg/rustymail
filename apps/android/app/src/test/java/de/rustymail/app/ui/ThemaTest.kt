package de.rustymail.app.ui

import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.test.junit4.v2.createComposeRule
import de.rustymail.app.kern.Farbschema
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class ThemaTest {
    @get:Rule val compose = createComposeRule()

    private data class Bild(
        val farben: String,
        val zusatz: Zusatzfarben,
        val markiert: TextSelectionColors,
    )

    private var wahl by mutableStateOf(false to Farbschema.STANDARD)
    private lateinit var gesehen: Bild
    private lateinit var hintergrundbild: Pair<ColorScheme, ColorScheme>
    private var aufbauten = 0

    private fun zeigen() =
        compose.setContent {
            val kontext = LocalContext.current
            hintergrundbild = dynamicLightColorScheme(kontext) to dynamicDarkColorScheme(kontext)
            RustyMailThema(wahl.first, wahl.second) {
                // Bleibt bei einem Wechsel stehen, sonst verlöre der Bildschirm seinen Zustand.
                remember { ++aufbauten }
                gesehen =
                    Bild(MaterialTheme.colorScheme.toString(), zusatzfarben, LocalTextSelectionColors.current)
            }
        }

    private fun nach(
        dunkel: Boolean,
        schema: Farbschema,
    ): Bild {
        wahl = dunkel to schema
        compose.waitForIdle()
        return gesehen
    }

    @Test
    fun standard_bleibt_in_den_farben_des_hintergrundbilds() {
        zeigen()
        for (dunkel in listOf(false, true)) {
            val bild = nach(dunkel, Farbschema.STANDARD)
            val schema = if (dunkel) hintergrundbild.second else hintergrundbild.first
            assertEquals(schema.toString(), bild.farben)
            assertEquals(zusatzfarben(schema), bild.zusatz)
            // Wie MaterialTheme sie selbst aus primary ableitet.
            assertEquals(schema.primary, bild.markiert.handleColor)
        }
    }

    @Test
    fun umschalten_wirkt_sofort_in_jede_richtung_ohne_rest_und_ohne_neuaufbau() {
        zeigen()
        val alle = listOf(false, true).flatMap { dunkel -> Farbschema.entries.map { dunkel to it } }
        val frisch = alle.associateWith { (dunkel, schema) -> nach(dunkel, schema) }
        assertEquals("vier verschiedene", alle.size, frisch.values.toSet().size)
        for (vorher in alle) {
            for (nachher in alle) {
                nach(vorher.first, vorher.second)
                assertEquals("$vorher → $nachher", frisch[nachher], nach(nachher.first, nachher.second))
            }
        }
        for (dunkel in listOf(false, true)) {
            val satz = if (dunkel) Bienenstock.Dunkel else Bienenstock.Hell
            val bild = frisch.getValue(dunkel to Farbschema.BIENENSTOCK)
            assertEquals(bienenstock(dunkel).toString(), bild.farben)
            assertEquals(zusatzfarben(satz), bild.zusatz)
            assertEquals(TextSelectionColors(satz.marke, satz.markierung), bild.markiert)
        }
        assertEquals(1, aufbauten)
    }
}
