package de.rustymail.app.schreiben.editor

import androidx.compose.foundation.text.input.TextFieldBuffer
import androidx.compose.ui.text.ParagraphStyle
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextIndent
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import de.rustymail.kern.Ausrichtung
import de.rustymail.kern.Blockart
import de.rustymail.kern.Schriftgroesse

// Wie die Absätze aussehen: Einzug, Ausrichtung, Größe — und wie sie in
// Compose voneinander getrennt werden.

/** Einzug je Listenebene und je Zitatebene, in dp. */
private const val LISTENEINZUG_DP = 20f
internal const val ZITATEINZUG_DP = 14f

/**
 * Wie viel größer die Überschriften und Größen sind — wie im HTML des Kerns
 * bei 16 px Grundschrift: h1 24 px, h2 20.8 px, h3 18.4 px, klein 12 px, groß 18 px.
 */
private val UEBERSCHRIFT = floatArrayOf(1.5f, 1.3f, 1.15f)
private const val KLEIN = 0.75f
private const val GROSS = 1.125f

private fun faktor(
    art: Blockart,
    groesse: Schriftgroesse,
): Float? =
    when {
        art is Blockart.Ueberschrift -> UEBERSCHRIFT[(art.stufe.toInt() - 1).coerceIn(0, UEBERSCHRIFT.lastIndex)]
        groesse == Schriftgroesse.KLEIN -> KLEIN
        groesse == Schriftgroesse.GROSS -> GROSS
        else -> null
    }

/**
 * Wo eine Zeile im Modell steht ([anfang] bis [ende]) und wie weit die
 * Marken sie in der Ausgabe verschieben: um [vorher] bis zu ihrer eigenen
 * Marke, um [nachher] samt ihr.
 */
internal class Zeile(
    val anfang: Int,
    val ende: Int,
    val vorher: Int,
    val nachher: Int,
) {
    val ausAnfang get() = anfang + vorher
    val ausEnde get() = ende + nachher
    val markenlaenge get() = nachher - vorher
}

/**
 * Legt Einzug, Ausrichtung und Größe der Zeilen über [puffer]; [orte] sagt,
 * wo jede Zeile in der Darstellung steht.
 */
internal fun absaetzeDarstellen(
    puffer: TextFieldBuffer,
    formtext: Formtext,
    orte: List<Zeile>,
    stil: Feldstil,
) {
    val zeilen = orte.size
    // Jeder Absatzstil beginnt in Compose ohnehin auf einer neuen Zeile; ein
    // `\n` dazu wäre eine Leerzeile mehr. Darum bekommen Zeilen gleicher
    // Form einen gemeinsamen Stil, in dem ihre Umbrüche bleiben; nur der
    // Umbruch hinter einer solchen Gruppe wird in der Darstellung ein
    // unsichtbares Zeichen gleicher Länge. Je Zeile wäre das bei langen
    // Texten zu teuer: jede Ersetzung kopiert den ganzen Text. Vor einer
    // leeren letzten Zeile bleibt der Umbruch: Er setzt die Zeile, in der
    // dann die Marke steht.
    val letzteLeer = zeilen > 1 && orte[zeilen - 1].ende == orte[zeilen - 1].anfang
    val absatzstile = Array(zeilen) { absatzstil(formtext.bloecke[it], orte[it], stil, mitBild(formtext, orte[it])) }
    var erste = 0
    while (erste < zeilen) {
        var letzte = erste
        while (letzte + 1 < zeilen && absatzstile[letzte + 1] == absatzstile[erste]) letzte++
        val umbruch = letzte < zeilen - 1
        val ende = orte[letzte].ausEnde
        if (umbruch && !(letzteLeer && letzte == zeilen - 2)) puffer.replace(ende, ende + 1, UNSICHTBAR)
        val bis = if (umbruch) ende + 1 else ende
        if (bis > orte[erste].ausAnfang) puffer.addStyle(absatzstile[erste], orte[erste].ausAnfang, bis)
        erste = letzte + 1
    }
    for (z in 0 until zeilen) groesseDarstellen(puffer, formtext.bloecke[z], orte[z])
}

/** Steht in der Darstellung für den Umbruch zwischen zwei Absätzen. */
internal const val UNSICHTBAR = "\u200B"

/** Steht in der Zeile ein Bild? */
private fun mitBild(
    formtext: Formtext,
    ort: Zeile,
): Boolean = (ort.anfang until ort.ende).any { formtext.formen[it].bild != null }

/**
 * Einzug, Ausrichtung und Zeilenhöhe einer Zeile — gleiche Zeilen teilen
 * sich einen Absatzstil. Eine Zeile [mitBild] bekommt keine feste Höhe:
 * Compose setzt sie für jede Zeile des Absatzes gleich, und das Bild
 * (ein Zeichen mit großer Schrift, siehe [darstellen]) läge über den
 * nächsten Zeilen. Ohne sie wird die Zeile so hoch wie ihr Inhalt.
 */
private fun absatzstil(
    block: Blockform,
    ort: Zeile,
    stil: Feldstil,
    mitBild: Boolean,
): ParagraphStyle {
    val einzugDp = block.zitat.toFloat() * ZITATEINZUG_DP + (block.listenebene?.toFloat() ?: 0f) * LISTENEINZUG_DP
    val ausrichtung =
        when (block.ausrichtung) {
            Ausrichtung.MITTE -> TextAlign.Center
            Ausrichtung.RECHTS -> TextAlign.End
            Ausrichtung.LINKS -> TextAlign.Unspecified
        }
    val ersteZeile = with(stil.dichte) { einzugDp.dp.toSp().value }
    // Die Marke hängt: Folgezeilen beginnen unter dem Text, nicht unter ihr.
    val haengend = ort.markenlaenge * stil.schrift * MARKENBREITE
    return ParagraphStyle(
        textAlign = ausrichtung,
        textIndent = TextIndent(firstLine = ersteZeile.sp, restLine = (ersteZeile + haengend).sp),
        lineHeight = if (mitBild) TextUnit.Unspecified else stil.zeilenhoehe,
    )
}

/** Schriftgröße und Überschrift einer Zeile. */
private fun groesseDarstellen(
    puffer: TextFieldBuffer,
    block: Blockform,
    ort: Zeile,
) {
    val faktor = faktor(block.art, block.groesse) ?: return
    if (ort.ausEnde <= ort.ausAnfang) return
    puffer.addStyle(
        SpanStyle(
            fontSize = faktor.em,
            fontWeight = if (block.art is Blockart.Ueberschrift) FontWeight.Bold else null,
        ),
        ort.ausAnfang,
        ort.ausEnde,
    )
}

/** Ungefähre Breite eines Zeichens der Marke, in Schriftgrößen. */
private const val MARKENBREITE = 0.55f
