package de.rustymail.app.schreiben.editor

import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import de.rustymail.app.absatz
import de.rustymail.app.lauf
import de.rustymail.core.ComposeDocument
import de.rustymail.core.InlineImage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

/**
 * Wie viel Platz ein Bild im Textfeld bekommt. Mit echter Textmessung
 * (NATIVE): Die Zeilenhöhen der Attrappe sagten darüber nichts.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class BildplatzTest {
    @get:Rule val compose = createComposeRule()

    private class Gemessen(
        val layout: TextLayoutResult,
        val bildzeile: Int,
        val dichte: Float,
        val feldhoehe: Float,
    ) {
        fun oben(zeile: Int) = layout.getLineTop(zeile) / dichte

        fun hoehe(zeile: Int) = (layout.getLineBottom(zeile) - layout.getLineTop(zeile)) / dichte
    }

    /** „Vor“, eine Zeile nur mit dem Bild, „Nach“ — in einem 300 dp breiten Feld. */
    private fun messen(bild: InlineImage): Gemessen {
        val bildblock = absatz("").copy(runs = listOf(lauf(BILDZEICHEN.toString()).copy(image = bild)))
        val editor = Schreibeditor(ComposeDocument(listOf(absatz("Vor"), bildblock, absatz("Nach"))))
        compose.setContent { Editorflaeche(editor, beiHtml = {}, modifier = Modifier.width(300.dp)) }
        compose.waitForIdle()
        val feld = (editor.teile.single() as Editorteil.Feld).feld
        val layout = feld.layout!!.invoke()!!
        val dichte = compose.density.density
        val knoten =
            compose
                .onNodeWithContentDescription("Nachricht")
                .fetchSemanticsNode()
        val bilder = feld.ausgabe.bilder
        val (bildstelle, _) = bilder.single()
        val bildzeile = layout.getLineForOffset(bildstelle)
        return Gemessen(layout, bildzeile, dichte, knoten.size.height / dichte)
    }

    @Test
    fun ein_hohes_bild_schiebt_die_folgezeile_unter_sich() {
        val m = messen(InlineImage("bild.1@rustymail", 200u, 280u, "Foto"))
        assertTrue("Bildzeile ${m.hoehe(m.bildzeile)} dp", m.hoehe(m.bildzeile) >= 280f)
        val folgezeile = m.oben(m.bildzeile + 1)
        assertTrue("Folgezeile bei $folgezeile dp", folgezeile >= m.oben(m.bildzeile) + 280f)
        // Das Feld wächst mit: drei Zeilen, eine davon so hoch wie das Bild.
        assertTrue("Feld ${m.feldhoehe} dp", m.feldhoehe >= 280f + 2 * 20f)
        // Die Zeilen ohne Bild behalten die Zeilenhöhe der Schrift.
        assertEquals(24f, m.hoehe(0), 0.5f)
        assertEquals(24f, m.hoehe(m.bildzeile + 1), 0.5f)
    }

    @Test
    fun ein_breites_bild_wird_auf_die_feldbreite_verkleinert_und_bekommt_deren_hoehe() {
        // 400 × 300 in 300 dp (abzüglich 4 dp Rand): 296 × 222.
        val m = messen(InlineImage("bild.2@rustymail", 400u, 300u, "Foto"))
        assertTrue("Bildzeile ${m.hoehe(m.bildzeile)} dp", m.hoehe(m.bildzeile) >= 222f)
        assertTrue("Bildzeile ${m.hoehe(m.bildzeile)} dp", m.hoehe(m.bildzeile) < 222f + 24f)
        val folgezeile = m.oben(m.bildzeile + 1)
        assertTrue("Folgezeile bei $folgezeile dp", folgezeile >= m.oben(m.bildzeile) + 222f)
    }
}
