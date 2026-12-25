package de.rustymail.app.schreiben.editor

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.layout.heightIn
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextInputSelection
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.unit.dp
import de.rustymail.app.SchreibhilfeAttrappe
import de.rustymail.app.absatz
import de.rustymail.app.lauf
import de.rustymail.core.BlockKind
import de.rustymail.core.ComposeBlock
import de.rustymail.core.ComposeDocument
import de.rustymail.core.DocumentRange
import de.rustymail.core.FontSize
import de.rustymail.core.TextAlign
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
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
        ComposeBlock(
            BlockKind.Preserved("<table><tr><td>T</td></tr></table>"),
            0u,
            FontSize.NORMAL,
            TextAlign.LEFT,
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

    private val clipboard
        get() = RuntimeEnvironment.getApplication().getSystemService(ClipboardManager::class.java)

    private fun copy(text: String) = clipboard.setPrimaryClip(ClipData.newPlainText("", text))

    private fun linking(text: String): Schreibeditor {
        val help = SchreibhilfeAttrappe()
        val document = ComposeDocument(listOf(absatz(text)))
        return Schreibeditor(document, verweisPruefen = help::verweis, suggestLink = help::suggestLink)
    }

    private fun lastRun(editor: Schreibeditor) =
        editor
            .dokument()
            .blocks
            .single()
            .runs
            .last()

    /** As on the desktop: the selected text names its own target. The clipboard does not matter then. */
    @Test
    fun the_link_dialog_suggests_what_the_selection_names() {
        copy("www.andere.example")
        val editor = linking("Siehe www.beispiel.example")
        zeigen(editor)
        compose.onNodeWithContentDescription("Nachricht").performTextInputSelection(TextRange(6, 26))
        compose.onNodeWithContentDescription("Link").performScrollTo().performClick()
        compose.onNodeWithText("https://www.beispiel.example").assertIsFocused()
        assertEquals("only a suggestion", null, lastRun(editor).link)
        compose.onNodeWithText("Übernehmen").performClick()
        compose.waitForIdle()
        assertEquals("www.beispiel.example", lastRun(editor).text)
        assertEquals("https://www.beispiel.example", lastRun(editor).link)
    }

    @Test
    fun without_a_selection_the_link_dialog_suggests_what_was_copied() {
        copy("anna@beispiel.example")
        val editor = linking("Siehe ")
        zeigen(editor)
        compose.onNodeWithContentDescription("Nachricht").performTextInputSelection(TextRange(6))
        compose.onNodeWithContentDescription("Link").performScrollTo().performClick()
        compose.onNodeWithText("mailto:anna@beispiel.example").assertExists()
        compose.onNodeWithText("Übernehmen").performClick()
        compose.waitForIdle()
        assertEquals("anna@beispiel.example", lastRun(editor).text)
        assertEquals("mailto:anna@beispiel.example", lastRun(editor).link)
    }

    /** Counter-check: ordinary text, selected or copied, is no suggestion. */
    @Test
    fun without_an_address_the_link_dialog_stays_empty() {
        copy("www.andere.example")
        val editor = linking("Siehe hier")
        zeigen(editor)
        compose.onNodeWithContentDescription("Nachricht").performTextInputSelection(TextRange(6, 10))
        compose.onNodeWithContentDescription("Link").performScrollTo().performClick()
        compose.onNodeWithText("www.andere.example", substring = true).assertDoesNotExist()
        compose.onNodeWithText("Abbrechen").performClick()
        copy("Bis morgen")
        compose.onNodeWithContentDescription("Nachricht").performTextInputSelection(TextRange(6))
        compose.onNodeWithContentDescription("Link").performScrollTo().performClick()
        compose.onNodeWithText("Bis morgen", substring = true).assertDoesNotExist()
    }

    /** The core counts blocks and UTF-16 units; a kept table is a block of its own. */
    @Test
    fun the_selection_as_the_core_counts_it() {
        val editor = Schreibeditor(ComposeDocument(listOf(absatz("Oben"), tabelle, absatz("Eins"), absatz("Zwei"))))
        assertEquals(null, editor.selection())
        val feld = (editor.teile[2] as Editorteil.Feld).feld
        editor.aktiv = feld
        feld.zustand.edit { selection = TextRange(7, 2) }
        assertEquals(DocumentRange(2u, 2u, 3u, 2u), editor.selection())
    }

    @Test
    fun a_revision_is_one_step_and_keeps_the_fields() {
        val before = ComposeDocument(listOf(absatz("Eins"), tabelle, absatz("Zwei")))
        val editor = Schreibeditor(before)
        val feld = editor.aktiv
        editor.revise(ComposeDocument(listOf(absatz("1"), tabelle, absatz("2"))))
        assertEquals(
            "1",
            editor
                .dokument()
                .blocks[0]
                .runs
                .single()
                .text,
        )
        assertSame("focus stays", feld, editor.aktiv)
        editor.rueckgaengig()
        assertEquals(before, editor.dokument())
        assertEquals(false, editor.kannZurueck)
    }

    /** Found on the emulator: gap color, quote indent and line height were gone until the next key. */
    @Test
    fun a_revision_is_drawn_with_its_styles() {
        val hilfe = SchreibhilfeAttrappe()
        val quote = absatz("Zitat").copy(quote = 1u)
        val editor =
            Schreibeditor(ComposeDocument(listOf(absatz("past am [Datum]"), quote)), gapsOf = hilfe::documentGaps)
        zeigen(editor)
        val feld = editor.aktiv!!

        fun drawn() =
            compose.runOnIdle {
                val text =
                    feld.layout!!
                        .invoke()!!
                        .layoutInput.text
                Triple(text.text, text.spanStyles.map { it.start to it.end }, text.paragraphStyles.size)
            }
        val before = drawn()
        assertTrue("$before", before.second.isNotEmpty() && before.third > 0)
        compose.runOnIdle { editor.revise(ComposeDocument(listOf(absatz("passt am [Datum]"), quote))) }
        val after = drawn()
        assertTrue("$after", after.first.startsWith("passt"))
        assertEquals("$after", before.second.map { it.first + 1 to it.second + 1 }.last(), after.second.last())
        assertEquals("$after", before.third, after.third)
        compose.runOnIdle { editor.rueckgaengig() }
        assertEquals(before, drawn())
    }

    /** Gaps move with the text and go when they are filled in. */
    @Test
    fun gaps_follow_the_text() {
        val hilfe = SchreibhilfeAttrappe()
        val editor =
            Schreibeditor(ComposeDocument(listOf(absatz("Hallo"), absatz("am [Datum]"))), gapsOf = hilfe::documentGaps)
        val feld = editor.aktiv!!
        assertEquals(listOf(9..15), feld.gaps)
        feld.aendern { _, _ -> einsetzen(0, 0, Formtext("X", listOf(Zeichenform.SCHLICHT))) }
        assertEquals(listOf(10..16), feld.gaps)
        feld.aendern { _, _ -> einsetzen(10, 17, Formtext("Montag", List(6) { Zeichenform.SCHLICHT })) }
        assertEquals(emptyList<String>(), editor.gapNames)
    }

    @Test
    fun getippt_fett_geschaltet_weitergetippt() {
        var meldungen = 0
        val editor = Schreibeditor(ComposeDocument(listOf(absatz(""))), beiAenderung = { meldungen++ })
        zeigen(editor)
        val feld = compose.onNodeWithContentDescription("Nachricht")
        feld.performTextInput("Hallo ")
        compose.onNodeWithContentDescription("Fett").performClick()
        feld.performTextInput("Welt")
        compose.waitForIdle()
        assertEquals(
            listOf(lauf("Hallo "), lauf("Welt").copy(bold = true)),
            editor
                .dokument()
                .blocks
                .single()
                .runs,
        )
        assertTrue("der Besitzer hört jede Änderung", meldungen >= 3)
    }

    @Test
    fun auswahl_als_liste_und_rueckgaengig() {
        val editor = Schreibeditor(ComposeDocument(listOf(absatz("eins"), absatz("zwei"))))
        zeigen(editor)
        val feld = compose.onNodeWithContentDescription("Nachricht")
        feld.performTextInputSelection(TextRange(0, 9))
        // Die Leiste ist breiter als der Bildschirm: erst hinschieben, wie mit dem Finger.
        compose.onNodeWithContentDescription("Aufzählung").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(
            listOf(BlockKind.Bullet(0u), BlockKind.Bullet(0u)),
            editor.dokument().blocks.map { it.kind },
        )
        compose.onNodeWithContentDescription("Rückgängig").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(listOf(absatz("eins"), absatz("zwei")), editor.dokument().blocks)
        compose.onNodeWithContentDescription("Wiederholen").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(BlockKind.Bullet(0u), editor.dokument().blocks[0].kind)
    }

    /** Eingabe in einem leeren Listenpunkt beendet die Liste — durch das echte Textfeld. */
    @Test
    fun eingabe_im_leeren_listenpunkt_ueber_das_textfeld() {
        val editor =
            Schreibeditor(
                ComposeDocument(
                    listOf(
                        ComposeBlock(
                            BlockKind.Bullet(0u),
                            0u,
                            FontSize.NORMAL,
                            TextAlign.LEFT,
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
                ComposeBlock(BlockKind.Bullet(0u), 0u, FontSize.NORMAL, TextAlign.LEFT, listOf(lauf("a"))),
                absatz("b"),
            ),
            editor.dokument().blocks,
        )
    }

    @Test
    fun eingefuegtes_mit_tabelle_teilt_das_feld_und_entfernen_fuegt_es_wieder_zusammen() {
        val editor = Schreibeditor(ComposeDocument(listOf(absatz("vorher nachher"))))
        zeigen(editor)
        compose.onNodeWithContentDescription("Nachricht").performTextInputSelection(TextRange(7))
        compose.runOnIdle {
            editor.einfuegen(ComposeDocument(listOf(absatz("neu"), tabelle, absatz("auch"))), emptyList())
        }
        compose.waitForIdle()
        assertEquals(
            listOf(absatz("vorher neu"), tabelle, absatz("auchnachher")),
            editor.dokument().blocks,
        )
        assertEquals(3, editor.teile.size)
        compose.runOnIdle { editor.bewahrtEntfernen(editor.teile[1] as Editorteil.Bewahrt) }
        compose.waitForIdle()
        assertEquals(listOf(absatz("vorher neu"), absatz("auchnachher")), editor.dokument().blocks)
        assertEquals(1, editor.teile.size)
        compose.runOnIdle { editor.rueckgaengig() }
        assertEquals(listOf(absatz("vorher neu"), tabelle, absatz("auchnachher")), editor.dokument().blocks)
    }

    @Test
    fun nach_einer_tabelle_am_ende_laesst_sich_weiterschreiben() {
        val editor = Schreibeditor(ComposeDocument(listOf(tabelle)))
        assertEquals(1, editor.teile.size)
        editor.absatzDanach(editor.teile[0] as Editorteil.Bewahrt)
        assertEquals(listOf(tabelle, absatz("")), editor.dokument().blocks)
    }

    @Test
    fun neue_bilder_sind_nur_die_noch_benutzten() {
        val editor = Schreibeditor(ComposeDocument(listOf(absatz(""))))
        zeigen(editor)
        val bild = de.rustymail.core.ComposeImage("bild.a@rustymail", "a.png", "image/png", byteArrayOf(1))
        compose.runOnIdle {
            editor
                .bildEinfuegen(
                    de.rustymail.core.EmbeddedImage(bild, de.rustymail.core.InlineImage(bild.contentId, 4u, 4u, "a")),
                )
        }
        assertEquals(listOf(bild), editor.neueBilder())
        compose.runOnIdle { editor.rueckgaengig() }
        assertEquals(
            "rückgängig gemacht, zeigt nichts mehr darauf",
            emptyList<de.rustymail.core.ComposeImage>(),
            editor.neueBilder(),
        )
    }

    @Test
    fun kopiert_wird_schlichter_text_ohne_unsichtbare_zeichen() {
        val editor =
            Schreibeditor(
                ComposeDocument(
                    listOf(
                        absatz("Hallo"),
                        absatz("eins").copy(kind = BlockKind.Bullet(0u)),
                        absatz("zwei").copy(kind = BlockKind.Numbered(0u)),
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

    /** Wie in der Schreibmaske: die Fläche ist höher als der kurze Text darin. */
    private fun hochZeigen(editor: Schreibeditor) {
        compose.setContent {
            Editorflaeche(editor, beiHtml = {}, modifier = Modifier.testTag("Flaeche").heightIn(min = 400.dp))
        }
    }

    private fun untenTippen() {
        compose.onNodeWithTag("Flaeche").performTouchInput { click(bottomCenter - Offset(0f, 10f)) }
        compose.waitForIdle()
    }

    @Test
    fun tipp_unter_den_text_setzt_die_marke_ans_ende() {
        val editor = Schreibeditor(ComposeDocument(listOf(absatz("Hallo"))))
        hochZeigen(editor)
        untenTippen()
        val feld = compose.onNodeWithContentDescription("Nachricht")
        feld.assertIsFocused()
        val textfeld = editor.teile.single() as Editorteil.Feld
        assertEquals(TextRange(textfeld.feld.zustand.text.length), textfeld.feld.auswahl)
        assertSame(textfeld.feld, editor.aktiv)
    }

    @Test
    fun tipp_unter_eine_tabelle_am_ende_oeffnet_einen_absatz() {
        val editor = Schreibeditor(ComposeDocument(listOf(absatz("Hallo"), tabelle)))
        hochZeigen(editor)
        untenTippen()
        assertEquals(listOf(absatz("Hallo"), tabelle, absatz("")), editor.dokument().blocks)
        val neu = editor.teile.last() as Editorteil.Feld
        assertSame(neu.feld, editor.aktiv)
        compose.onAllNodesWithContentDescription("Nachricht")[1].assertIsFocused()
    }
}
