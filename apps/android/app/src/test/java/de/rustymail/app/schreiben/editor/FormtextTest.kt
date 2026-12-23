package de.rustymail.app.schreiben.editor

import de.rustymail.app.absatz
import de.rustymail.app.lauf
import de.rustymail.core.BlockKind
import de.rustymail.core.ComposeBlock
import de.rustymail.core.ComposeDocument
import de.rustymail.core.FontSize
import de.rustymail.core.InlineImage
import de.rustymail.core.TextAlign
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Das Modell des Editors ohne Compose: Rundlauf zum Schreibdokument und
 * was beim Tippen geschieht — dieselben Regeln wie `bearbeiten` im Kern.
 */
class FormtextTest {
    private val logo = InlineImage("bild.1@rustymail", 120u, 40u, "Logo")

    /** Alles, was ein Schreibdokument tragen kann — geordnet, wie der Kern es liefert. */
    private val alles =
        ComposeDocument(
            listOf(
                block(BlockKind.Heading(2u), lauf("Treffen")),
                block(
                    BlockKind.Paragraph,
                    lauf("Wir "),
                    lauf("sehen").copy(bold = true),
                    lauf(" uns ").copy(italic = true, underline = true),
                    lauf("nicht").copy(strikethrough = true, color = "#c0392b"),
                    lauf(" am "),
                    lauf("Donnerstag").copy(link = "https://example.org/kalender"),
                    lauf("\nzweite Zeile im selben Absatz"),
                ),
                absatz(""),
                block(BlockKind.Bullet(0u), lauf("Kaffee")),
                block(BlockKind.Bullet(1u), lauf("mit Milch")),
                block(BlockKind.Numbered(0u), lauf("eins")),
                block(BlockKind.Numbered(0u), lauf("zwei")),
                block(BlockKind.Paragraph, lauf("klein"))
                    .copy(size = FontSize.SMALL, align = TextAlign.CENTER),
                block(BlockKind.Paragraph, lauf("Text vor dem Bild "), bildlauf(logo), lauf(" danach")),
                block(BlockKind.Paragraph, bildlauf(logo.copy(contentId = "bild.2@rustymail")), bildlauf(logo)),
                block(BlockKind.Preserved("<table><tr><td>Tabelle</td></tr></table>")),
                block(BlockKind.Paragraph, lauf("zitiert")).copy(quote = 2u),
                block(BlockKind.Paragraph, lauf("rechts"))
                    .copy(align = TextAlign.RIGHT, size = FontSize.LARGE),
                block(BlockKind.Preserved("<hr>")),
                block(BlockKind.Preserved("<table><tr><td>Signatur</td></tr></table>")),
            ),
        )

    @Test
    fun dokument_editor_dokument_ist_verlustfrei() {
        val teile = teile(alles)
        assertEquals("Text, bewahrt, Text, bewahrt, bewahrt", 5, teile.size)
        assertEquals(alles, dokument(teile))
    }

    /** Gegenprobe: Der Vergleich merkt, wenn etwas verloren geht. */
    @Test
    fun der_rundlauf_merkt_einen_verlust() {
        val teile = teile(alles)
        val text = (teile[0] as Teil.Text).formtext
        text.bloecke[0] = text.bloecke[0].copy(art = BlockKind.Paragraph)
        assertFalse(alles == dokument(teile))
    }

    @Test
    fun ein_umbruch_im_absatz_ist_kein_neuer_absatz() {
        val text = formtext(listOf(block(BlockKind.Paragraph, lauf("a\nb"))))
        assertEquals("a${ZEILENUMBRUCH}b", text.text)
        assertEquals(1, text.bloecke.size)
    }

    @Test
    fun ein_leeres_dokument_wird_ein_leerer_absatz() {
        assertEquals(ComposeDocument(listOf(absatz(""))), dokument(teile(ComposeDocument(emptyList()))))
    }

    // --- Tippen -------------------------------------------------------------

    private fun getippt(
        text: Formtext,
        stelle: Int,
        neu: String,
    ) = text.abgleichen(text.text.substring(0, stelle) + neu + text.text.substring(stelle))

    @Test
    fun im_fetten_wort_wird_fett_weitergetippt_hinter_einem_link_nicht_verlinkt() {
        val text = formtext(alles.blocks.subList(1, 2))
        val nachSehen = text.text.indexOf("sehen") + 5
        getippt(text, nachSehen, "d")
        assertTrue(text.formen[nachSehen].fett)
        val nachLink = text.text.indexOf("Donnerstag") + "Donnerstag".length
        getippt(text, nachLink, "s")
        assertEquals(null, text.formen[nachLink].verweis)
        // Mitten im Link bleibt er Link.
        getippt(text, nachLink - 3, "x")
        assertEquals("https://example.org/kalender", text.formen[nachLink - 3].verweis)
    }

    @Test
    fun fett_ohne_auswahl_gilt_fuer_das_naechste_getippte() {
        val text = Formtext("Hallo ")
        text.merkmalUmschalten(6, 6, Merkmal.FETT)
        getippt(text, 6, "W")
        getippt(text, 7, "elt")
        assertEquals(List(6) { false } + List(4) { true }, text.formen.map { it.fett })
        // Anderswo getippt, gilt sie nicht.
        text.merkmalUmschalten(0, 0, Merkmal.KURSIV)
        getippt(text, 3, "x")
        assertFalse(text.formen[3].kursiv)
    }

    @Test
    fun eingabe_im_listenpunkt_setzt_die_liste_fort_im_leeren_rueckt_sie_aus() {
        val text = formtext(listOf(block(BlockKind.Bullet(1u), lauf("Kaffee"))))
        val ende = text.text.length
        val mitUmbruch = text.text + "\n"
        assertFalse(text.eingabeAbfangen(mitUmbruch))
        text.abgleichen(mitUmbruch)
        assertEquals(listOf(BlockKind.Bullet(1u), BlockKind.Bullet(1u)), text.bloecke.map { it.art })
        // Im leeren Punkt: ausrücken statt neuer Zeile, zuletzt kein Punkt mehr.
        assertTrue(text.eingabeAbfangen(text.text + "\n"))
        assertEquals(BlockKind.Bullet(0u), text.bloecke[1].art)
        assertTrue(text.eingabeAbfangen(text.text + "\n"))
        assertEquals(BlockKind.Paragraph, text.bloecke[1].art)
        assertFalse(text.eingabeAbfangen(text.text + "\n"))
        assertEquals(ende + 1, text.text.length)
    }

    @Test
    fun ruecktaste_am_anfang_nimmt_erst_die_form_dann_verbindet_sie() {
        val text =
            formtext(
                listOf(absatz("oben"), block(BlockKind.Numbered(0u), lauf("unten")).copy(quote = 1u)),
            )
        val ohneUmbruch = text.text.replace("\n", "")
        assertTrue(text.eingabeAbfangen(ohneUmbruch))
        assertEquals(BlockKind.Paragraph, text.bloecke[1].art)
        assertTrue(text.eingabeAbfangen(ohneUmbruch))
        assertEquals(0u, text.bloecke[1].zitat)
        assertFalse(text.eingabeAbfangen(ohneUmbruch))
        text.abgleichen(ohneUmbruch)
        assertEquals(listOf(absatz("obenunten")), bloecke(text))
    }

    @Test
    fun ein_leerer_absatz_nimmt_beim_verbinden_die_form_des_unteren_an() {
        val text = formtext(listOf(absatz(""), block(BlockKind.Bullet(0u), lauf("Punkt"))))
        text.abgleichen("Punkt")
        assertEquals(listOf(block(BlockKind.Bullet(0u), lauf("Punkt"))), bloecke(text))
    }

    @Test
    fun eingabe_am_anfang_einer_ueberschrift_schiebt_sie_nach_unten() {
        val text = formtext(listOf(block(BlockKind.Heading(1u), lauf("Titel"))))
        text.abgleichen("\nTitel")
        assertEquals(listOf(BlockKind.Paragraph, BlockKind.Heading(1u)), text.bloecke.map { it.art })
        // Am Ende geteilt, setzt sie sich als Absatz fort.
        text.abgleichen("\nTitel\n")
        assertEquals(BlockKind.Paragraph, text.bloecke[2].art)
    }

    // --- Formen -------------------------------------------------------------

    @Test
    fun ein_merkmal_schaltet_an_und_aus_bilder_bleiben_wie_sie_sind() {
        val text = formtext(alles.blocks.subList(8, 9))
        text.merkmalUmschalten(0, text.text.length, Merkmal.FETT)
        assertTrue(bloecke(text)[0].runs.filter { it.image == null }.all { it.bold })
        assertFalse(bloecke(text)[0].runs.first { it.image != null }.bold)
        text.merkmalUmschalten(0, text.text.length, Merkmal.FETT)
        assertEquals(alles.blocks[8], bloecke(text)[0])
    }

    @Test
    fun listen_ein_und_ausruecken_und_zuruecknehmen() {
        val text = Formtext("a\nb\nc")
        text.absatzformSetzen(0, 5, Absatzform.Nummeriert)
        assertEquals(listOf(1u, 2u, 3u), text.nummern())
        text.einruecken(2, 2, 1)
        assertEquals(listOf(1u, 1u, 2u), text.nummern())
        text.absatzformSetzen(0, 5, Absatzform.Nummeriert)
        assertTrue("derselbe Knopf schaltet aus", text.bloecke.all { it.art == BlockKind.Paragraph })
    }

    @Test
    fun formatierung_entfernen_laesst_links_listen_und_zitate() {
        val text = formtext(alles.blocks.subList(0, 2))
        text.bloecke[1] = text.bloecke[1].copy(zitat = 1u)
        text.formatierungEntfernen(0, text.text.length)
        val ergebnis = bloecke(text)
        assertEquals(BlockKind.Paragraph, ergebnis[0].kind)
        assertEquals(1u, ergebnis[1].quote)
        assertTrue(ergebnis[1].runs.none { it.bold || it.italic || it.strikethrough || it.color != null })
        assertEquals("https://example.org/kalender", ergebnis[1].runs.firstNotNullOf { it.link })
    }

    @Test
    fun link_einfuegen_und_den_ganzen_link_finden() {
        val text = Formtext("Siehe ")
        val ende = text.verweisEinfuegen(6, 6, "hier", "https://example.org")
        assertEquals(10, ende)
        assertEquals(6 until 10 to "https://example.org", text.verweisBei(8))
        assertEquals(6 until 10 to "https://example.org", text.verweisBei(10))
        assertEquals(null, text.verweisBei(3))
    }

    // --- Einfügen -----------------------------------------------------------

    @Test
    fun mehrere_absaetze_einfuegen_teilt_die_zeile() {
        val text = Formtext("AnfangEnde")
        val teil = formtext(listOf(absatz("eins"), block(BlockKind.Bullet(0u), lauf("zwei"))))
        val marke = text.einsetzen(6, 6, teil)
        assertEquals(
            listOf(absatz("Anfangeins"), block(BlockKind.Bullet(0u), lauf("zweiEnde"))),
            bloecke(text),
        )
        assertEquals("Anfangeins\nzwei".length, marke)
    }

    @Test
    fun ein_absatz_eingefuegt_behaelt_die_form_der_zeile() {
        val text = formtext(listOf(block(BlockKind.Bullet(0u), lauf("ab"))))
        text.einsetzen(1, 1, formtext(listOf(block(BlockKind.Heading(1u), lauf("X").copy(bold = true)))))
        assertEquals(
            listOf(block(BlockKind.Bullet(0u), lauf("a"), lauf("X").copy(bold = true), lauf("b"))),
            bloecke(text),
        )
    }

    @Test
    fun eingefuegtes_steht_im_zitat_in_das_es_kommt() {
        val text = formtext(listOf(absatz("x").copy(quote = 1u)))
        text.einsetzen(1, 1, formtext(listOf(absatz("a"), absatz("b"))))
        assertEquals(listOf(1u, 1u), text.bloecke.map { it.zitat })
    }

    @Test
    fun teilen_und_wieder_anhaengen_ergibt_dasselbe() {
        val text = formtext(alles.blocks.subList(0, 7))
        val (kopf, schwanz) = text.teilen(12, 12)
        kopf.anhaengenImAbsatz(schwanz)
        assertEquals(alles.blocks.subList(0, 7), bloecke(kopf))
    }

    private fun block(
        art: BlockKind,
        vararg laeufe: de.rustymail.core.Run,
    ) = ComposeBlock(art, 0u, FontSize.NORMAL, TextAlign.LEFT, laeufe.toList())

    private fun bildlauf(bild: InlineImage) = lauf(BILDZEICHEN.toString()).copy(image = bild)
}
