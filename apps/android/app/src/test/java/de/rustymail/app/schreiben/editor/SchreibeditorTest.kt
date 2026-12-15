package de.rustymail.app.schreiben.editor

import android.content.ClipboardManager
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextInputSelection
import androidx.compose.ui.text.TextRange
import de.rustymail.app.absatz
import de.rustymail.app.lauf
import de.rustymail.kern.Ausrichtung
import de.rustymail.kern.Blockart
import de.rustymail.kern.Schreibblock
import de.rustymail.kern.Schreibdokument
import de.rustymail.kern.Schriftgroesse
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/**
 * Der Editor mit echtem Compose-Textfeld: getippt über die Semantik wie von
 * einer Tastatur, formatiert über die Leiste — und was am Ende als
 * Schreibdokument herauskommt.
 */
@RunWith(RobolectricTestRunner::class)
class SchreibeditorTest {
    @get:Rule val compose = createComposeRule()

    private val tabelle =
        Schreibblock(
            Blockart.Bewahrt("<table><tr><td>T</td></tr></table>"),
            0u,
            Schriftgroesse.NORMAL,
            Ausrichtung.LINKS,
            emptyList(),
        )

    private fun zeigen(editor: Schreibeditor) {
        compose.setContent {
            androidx.compose.foundation.layout.Column {
                Werkzeugleiste(editor, bildEinfuegen = {})
                Editorflaeche(editor, beiHtml = {})
            }
        }
    }

    @Test
    fun getippt_fett_geschaltet_weitergetippt() {
        var meldungen = 0
        val editor = Schreibeditor(Schreibdokument(listOf(absatz(""))), beiAenderung = { meldungen++ })
        zeigen(editor)
        val feld = compose.onNodeWithContentDescription("Nachricht")
        feld.performTextInput("Hallo ")
        compose.onNodeWithContentDescription("Fett").performClick()
        feld.performTextInput("Welt")
        compose.waitForIdle()
        assertEquals(
            listOf(lauf("Hallo "), lauf("Welt").copy(fett = true)),
            editor
                .dokument()
                .bloecke
                .single()
                .laeufe,
        )
        assertTrue("der Besitzer hört jede Änderung", meldungen >= 3)
    }

    @Test
    fun auswahl_als_liste_und_rueckgaengig() {
        val editor = Schreibeditor(Schreibdokument(listOf(absatz("eins"), absatz("zwei"))))
        zeigen(editor)
        val feld = compose.onNodeWithContentDescription("Nachricht")
        feld.performTextInputSelection(TextRange(0, 9))
        // Die Leiste ist breiter als der Bildschirm: erst hinschieben, wie mit dem Finger.
        compose.onNodeWithContentDescription("Aufzählung").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(
            listOf(Blockart.Aufzaehlung(0u), Blockart.Aufzaehlung(0u)),
            editor.dokument().bloecke.map { it.art },
        )
        compose.onNodeWithContentDescription("Rückgängig").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(listOf(absatz("eins"), absatz("zwei")), editor.dokument().bloecke)
        compose.onNodeWithContentDescription("Wiederholen").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(Blockart.Aufzaehlung(0u), editor.dokument().bloecke[0].art)
    }

    /** Eingabe in einem leeren Listenpunkt beendet die Liste — durch das echte Textfeld. */
    @Test
    fun eingabe_im_leeren_listenpunkt_ueber_das_textfeld() {
        val editor =
            Schreibeditor(
                Schreibdokument(
                    listOf(
                        Schreibblock(
                            Blockart.Aufzaehlung(0u),
                            0u,
                            Schriftgroesse.NORMAL,
                            Ausrichtung.LINKS,
                            listOf(lauf("a")),
                        ),
                    ),
                ),
            )
        zeigen(editor)
        val feld = compose.onNodeWithContentDescription("Nachricht")
        feld.performTextInputSelection(TextRange(1))
        feld.performTextInput("\n")
        feld.performTextInput("\n")
        feld.performTextInput("b")
        compose.waitForIdle()
        assertEquals(
            listOf(
                Schreibblock(Blockart.Aufzaehlung(0u), 0u, Schriftgroesse.NORMAL, Ausrichtung.LINKS, listOf(lauf("a"))),
                absatz("b"),
            ),
            editor.dokument().bloecke,
        )
    }

    @Test
    fun eingefuegtes_mit_tabelle_teilt_das_feld_und_entfernen_fuegt_es_wieder_zusammen() {
        val editor = Schreibeditor(Schreibdokument(listOf(absatz("vorher nachher"))))
        zeigen(editor)
        compose.onNodeWithContentDescription("Nachricht").performTextInputSelection(TextRange(7))
        compose.runOnIdle {
            editor.einfuegen(Schreibdokument(listOf(absatz("neu"), tabelle, absatz("auch"))), emptyList())
        }
        compose.waitForIdle()
        assertEquals(
            listOf(absatz("vorher neu"), tabelle, absatz("auchnachher")),
            editor.dokument().bloecke,
        )
        assertEquals(3, editor.teile.size)
        compose.runOnIdle { editor.bewahrtEntfernen(editor.teile[1] as Editorteil.Bewahrt) }
        compose.waitForIdle()
        assertEquals(listOf(absatz("vorher neu"), absatz("auchnachher")), editor.dokument().bloecke)
        assertEquals(1, editor.teile.size)
        compose.runOnIdle { editor.rueckgaengig() }
        assertEquals(listOf(absatz("vorher neu"), tabelle, absatz("auchnachher")), editor.dokument().bloecke)
    }

    @Test
    fun nach_einer_tabelle_am_ende_laesst_sich_weiterschreiben() {
        val editor = Schreibeditor(Schreibdokument(listOf(tabelle)))
        assertEquals(1, editor.teile.size)
        editor.absatzDanach(editor.teile[0] as Editorteil.Bewahrt)
        assertEquals(listOf(tabelle, absatz("")), editor.dokument().bloecke)
    }

    @Test
    fun neue_bilder_sind_nur_die_noch_benutzten() {
        val editor = Schreibeditor(Schreibdokument(listOf(absatz(""))))
        zeigen(editor)
        val bild = de.rustymail.kern.Bild("bild.a@rustymail", "a.png", "image/png", byteArrayOf(1))
        compose.runOnIdle {
            editor
                .bildEinfuegen(
                    de.rustymail.kern.Eingebettet(bild, de.rustymail.kern.Inlinebild(bild.contentId, 4u, 4u, "a")),
                )
        }
        assertEquals(listOf(bild), editor.neueBilder())
        compose.runOnIdle { editor.rueckgaengig() }
        assertEquals(
            "rückgängig gemacht, zeigt nichts mehr darauf",
            emptyList<de.rustymail.kern.Bild>(),
            editor.neueBilder(),
        )
    }

    @Test
    fun kopiert_wird_schlichter_text_ohne_unsichtbare_zeichen() {
        val editor =
            Schreibeditor(
                Schreibdokument(
                    listOf(
                        absatz("Hallo"),
                        absatz("eins").copy(art = Blockart.Aufzaehlung(0u)),
                        absatz("zwei").copy(art = Blockart.Nummeriert(0u)),
                        // Selbst getippt, keine Marke: bleibt.
                        absatz("1. Mai"),
                    ),
                ),
            )
        zeigen(editor)
        val feld = compose.onNodeWithContentDescription("Nachricht")
        feld.performTextInputSelection(TextRange(0, 22))
        feld.performSemanticsAction(SemanticsActions.CopyText)
        compose.waitForIdle()
        val ablage =
            RuntimeEnvironment
                .getApplication()
                .getSystemService(ClipboardManager::class.java)
        assertEquals(
            listOf("Hallo", "eins", "zwei", "1. Mai").joinToString("\n"),
            ablage.primaryClip
                ?.getItemAt(0)
                ?.text
                .toString(),
        )
    }
}
