package de.rustymail.app.schreiben.editor

import androidx.compose.foundation.text.input.TextFieldBuffer
import androidx.compose.foundation.text.input.insert
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import de.rustymail.core.InlineImage
import kotlin.math.roundToInt

/** Die Aufzählungszeichen, je Ebene reihum. */
private val PUNKTE = listOf("• ", "◦ ", "▪ ")

/** Die Marke vor einem Listenpunkt; sie steht nur in der Darstellung. */
internal fun marke(
    block: Blockform,
    nummer: UInt?,
): String {
    val ebene = block.listenebene
    return when {
        ebene == null -> ""
        nummer != null -> "$nummer. "
        else -> PUNKTE[(ebene % PUNKTE.size.toUInt()).toInt()]
    }
}

/**
 * Legt die Auszeichnung von [formtext] über den Text in [puffer]: Marken
 * vor Listenpunkte, Absatzformen, Läufe, Platz für Bilder. Gibt zurück, wo
 * was gelandet ist — für Zitatbalken und Bilder, die darüber gezeichnet werden.
 */
internal fun darstellen(
    puffer: TextFieldBuffer,
    formtext: Formtext,
    stil: Feldstil,
    gaps: List<IntRange> = emptyList(),
): Ausgabe {
    val anfaenge = formtext.zeilenanfaenge()
    val nummern = formtext.nummern()
    val zeilen = anfaenge.size
    // Compose bricht an U+2028 nicht um, er erschiene als Kästchen. In der
    // Darstellung wird er ein Umbruch; gleich lang, die Stellen bleiben.
    formtext.text.forEachIndexed { i, zeichen ->
        if (zeichen == ZEILENUMBRUCH) puffer.replace(i, i + 1, "\n")
    }
    val marken = Array(zeilen) { marke(formtext.bloecke[it], nummern[it]) }
    // Von hinten, damit die vorderen Stellen gelten.
    for (z in zeilen - 1 downTo 0) {
        if (marken[z].isNotEmpty()) puffer.insert(anfaenge[z], marken[z])
    }
    var schub = 0
    val orte =
        List(zeilen) { z ->
            val vorher = schub
            schub += marken[z].length
            Zeile(anfaenge[z], formtext.zeilenende(anfaenge[z]), vorher, schub)
        }
    absaetzeDarstellen(puffer, formtext, orte, stil)
    val bilder = mutableListOf<Pair<Int, InlineImage>>()
    for (z in 0 until zeilen) {
        val ort = orte[z]
        if (ort.markenlaenge > 0) {
            puffer.addStyle(SpanStyle(color = stil.markenfarbe), ort.ausAnfang, ort.ausAnfang + ort.markenlaenge)
        }
        laeufeDarstellen(puffer, formtext, ort, stil, bilder)
    }
    for (gap in gaps) {
        val shift = orte.lastOrNull { it.anfang <= gap.first }?.nachher ?: 0
        if (gap.last < formtext.text.length) {
            puffer.addStyle(SpanStyle(background = stil.gapColor), gap.first + shift, gap.last + 1 + shift)
        }
    }
    return Ausgabe(
        IntArray(zeilen) { orte[it].ausAnfang },
        IntArray(zeilen) { orte[it].ausEnde },
        IntArray(zeilen) { formtext.bloecke[it].zitat.toInt() },
        bilder,
        IntArray(zeilen) { orte[it].markenlaenge },
    )
}

private fun laeufeDarstellen(
    puffer: TextFieldBuffer,
    formtext: Formtext,
    ort: Zeile,
    stil: Feldstil,
    bilder: MutableList<Pair<Int, InlineImage>>,
) {
    val ende = ort.ende
    val schub = ort.nachher
    var i = ort.anfang
    while (i < ende) {
        val form = formtext.formen[i]
        var j = i + 1
        while (j < ende && formtext.formen[j] == form && form.bild == null) j++
        val bild = form.bild
        if (bild != null) {
            puffer.addStyle(bildplatz(bild, stil), i + schub, j + schub)
            bilder += (i + schub) to bild
        } else {
            spanstil(form, stil)?.let { puffer.addStyle(it, i + schub, j + schub) }
        }
        i = j
    }
}

/**
 * Die Anzeigegröße eines Bildes in dp: wie im Lauf angegeben, ohne Angabe
 * so groß wie die Datei ([masse]), höchstens so breit wie das Feld.
 */
internal fun anzeigegroesse(
    bild: InlineImage,
    breiteDp: Float,
    masse: (String) -> Pair<Int, Int>?,
): Pair<Float, Float> {
    val datei = if (bild.width == 0u || bild.height == 0u) masse(bild.contentId) else null
    val breite = (datei?.first?.toFloat() ?: bild.width.toFloat()).coerceAtLeast(1f)
    val hoehe = (datei?.second?.toFloat() ?: bild.height.toFloat()).coerceAtLeast(1f)
    val hoechstens = (breiteDp - BILDRAND_DP).coerceAtLeast(BILD_MINDESTENS_DP)
    return if (breite > hoechstens) hoechstens to hoehe * hoechstens / breite else breite to hoehe
}

/** Etwas Luft rechts vom Bild, und so schmal wird keins. */
private const val BILDRAND_DP = 4f
private const val BILD_MINDESTENS_DP = 16f

/**
 * Ein Textfeld kennt keine eingebetteten Objekte. Das Bildzeichen bekommt
 * darum eine Schrift so hoch wie das Bild und Abstand so breit wie das Bild,
 * unsichtbar; das Bild wird in diesen Platz gezeichnet.
 */
private fun bildplatz(
    bild: InlineImage,
    stil: Feldstil,
): SpanStyle {
    val (breite, hoehe) = anzeigegroesse(bild, stil.breiteDp, stil.bildmasse)
    return with(stil.dichte) {
        SpanStyle(
            color = Color.Transparent,
            fontSize = (hoehe / ZEILENHOEHE).dp.toSp(),
            letterSpacing = breite.dp.toSp(),
        )
    }
}

/** Zeilenhöhe der Schrift im Verhältnis zur Größe. */
private const val ZEILENHOEHE = 1.17f

private fun spanstil(
    form: Zeichenform,
    stil: Feldstil,
): SpanStyle? {
    if (form == Zeichenform.SCHLICHT) return null
    val linien =
        listOfNotNull(
            TextDecoration.Underline.takeIf { form.unterstrichen || form.verweis != null },
            TextDecoration.LineThrough.takeIf { form.durchgestrichen },
        )
    val farbe =
        when {
            form.verweis != null -> stil.verweisfarbe
            else -> form.farbe?.let { farbeLesen(it, stil) }
        }
    return SpanStyle(
        color = farbe ?: Color.Unspecified,
        fontWeight = if (form.fett) FontWeight.Bold else null,
        fontStyle = if (form.kursiv) FontStyle.Italic else null,
        textDecoration = if (linien.isEmpty()) null else TextDecoration.combine(linien),
    )
}

/**
 * `#rrggbb` als Farbe. Im Dunkeln wird eine sehr dunkle Schrift (meist das
 * Schwarz einer Signatur) in der Textfarbe gezeigt — gesendet wird sie, wie
 * sie ist.
 */
internal fun farbeLesen(
    hex: String,
    stil: Feldstil? = null,
): Color? {
    val wert = hex.removePrefix("#").takeIf { it.length == HEXSTELLEN }?.toLongOrNull(HEX) ?: return null
    val farbe = Color(DECKEND or wert)
    return if (stil != null && stil.dunkel && farbe.luminance() < DUNKEL_GRENZE) stil.textfarbe else farbe
}

private const val HEX = 16
private const val HEXSTELLEN = 6
private const val DECKEND = 0xFF000000
private const val DUNKEL_GRENZE = 0.06f

/**
 * Zeichnet über dem Feld, was ein Textfeld nicht kann: Zitatbalken links
 * neben zitierten Absätzen und die Bilder in ihren Platz.
 */
internal fun Modifier.ueberlagerung(
    feld: Formatfeld,
    balkenfarbe: Color,
    bild: (String) -> ImageBitmap?,
): Modifier =
    drawWithContent {
        val layout = feld.layout?.invoke()
        val ausgabe = feld.ausgabe
        val laenge = layout?.layoutInput?.text?.length ?: 0
        if (layout != null) {
            val breite = 3.dp.toPx()
            val abstand = ZITATEINZUG_DP.dp.toPx()
            for (z in ausgabe.zitat.indices) {
                val tiefe = ausgabe.zitat[z]
                if (tiefe == 0) continue
                val von = ausgabe.zeilenanfaenge[z].coerceAtMost(laenge)
                val bis = (ausgabe.zeilenenden[z]).coerceAtMost(laenge)
                val oben = layout.getLineTop(layout.getLineForOffset(von))
                val unten = layout.getLineBottom(layout.getLineForOffset(bis))
                for (ebene in 0 until tiefe) {
                    drawRect(
                        balkenfarbe,
                        topLeft = Offset(ebene * abstand + 2.dp.toPx(), oben),
                        size = Size(breite, unten - oben),
                    )
                }
            }
        }
        drawContent()
        if (layout != null) {
            for ((stelle, inline) in ausgabe.bilder) {
                if (stelle >= laenge) continue
                val kasten = layout.getBoundingBox(stelle)
                val (b, h) = anzeigegroesse(inline, size.width / density) { bild(it)?.let { g -> g.width to g.height } }
                val ziel = IntSize(b.dp.toPx().roundToInt(), h.dp.toPx().roundToInt())
                // Unten auf der Grundlinie der Zeile, nie über ihr hinaus.
                val oben = (kasten.bottom - ziel.height).roundToInt().coerceAtLeast(kasten.top.roundToInt())
                val ort = IntOffset(kasten.left.roundToInt(), oben)
                val grafik = bild(inline.contentId)
                if (grafik != null) {
                    drawImage(grafik, dstOffset = ort, dstSize = ziel)
                } else {
                    // Noch nicht gelesen oder kein Bild: ein Platzhalter in der Balkenfarbe.
                    drawRect(
                        balkenfarbe.copy(alpha = PLATZHALTER_ALPHA),
                        Offset(ort.x.toFloat(), ort.y.toFloat()),
                        Size(ziel.width.toFloat(), ziel.height.toFloat()),
                    )
                }
            }
        }
    }

private const val PLATZHALTER_ALPHA = 0.3f
