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
import androidx.compose.ui.text.ParagraphStyle
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextIndent
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import de.rustymail.kern.Ausrichtung
import de.rustymail.kern.Blockart
import de.rustymail.kern.Inlinebild
import de.rustymail.kern.Schriftgroesse
import kotlin.math.roundToInt

/** Einzug je Listenebene und je Zitatebene, in dp. */
private const val LISTENEINZUG_DP = 20f
private const val ZITATEINZUG_DP = 14f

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
 * Wo eine Zeile im Modell steht ([anfang] bis [ende]) und wie weit die
 * Marken sie in der Ausgabe verschieben: um [vorher] bis zu ihrer eigenen
 * Marke, um [nachher] samt ihr.
 */
private class Zeile(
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
 * Legt die Auszeichnung von [formtext] über den Text in [puffer]: Marken
 * vor Listenpunkte, Absatzformen, Läufe, Platz für Bilder. Gibt zurück, wo
 * was gelandet ist — für Zitatbalken und Bilder, die darüber gezeichnet werden.
 */
internal fun darstellen(
    puffer: TextFieldBuffer,
    formtext: Formtext,
    stil: Feldstil,
): Ausgabe {
    val anfaenge = formtext.zeilenanfaenge()
    val nummern = formtext.nummern()
    val zeilen = anfaenge.size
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
    val bilder = mutableListOf<Pair<Int, Inlinebild>>()
    for (z in 0 until zeilen) {
        val ort = orte[z]
        absatzDarstellen(puffer, formtext.bloecke[z], ort, stil)
        if (ort.markenlaenge > 0) {
            puffer.addStyle(SpanStyle(color = stil.markenfarbe), ort.ausAnfang, ort.ausAnfang + ort.markenlaenge)
        }
        laeufeDarstellen(puffer, formtext, ort, stil, bilder)
    }
    return Ausgabe(
        IntArray(zeilen) { orte[it].ausAnfang },
        IntArray(zeilen) { orte[it].ausEnde },
        IntArray(zeilen) { formtext.bloecke[it].zitat.toInt() },
        bilder,
    )
}

private fun absatzDarstellen(
    puffer: TextFieldBuffer,
    block: Blockform,
    ort: Zeile,
    stil: Feldstil,
) {
    val anfang = ort.ausAnfang
    val ende = ort.ausEnde
    if (ende <= anfang) return
    val einzugDp = block.zitat.toFloat() * ZITATEINZUG_DP + (block.listenebene?.toFloat() ?: 0f) * LISTENEINZUG_DP
    val ausrichtung =
        when (block.ausrichtung) {
            Ausrichtung.MITTE -> TextAlign.Center
            Ausrichtung.RECHTS -> TextAlign.End
            Ausrichtung.LINKS -> null
        }
    if (einzugDp > 0f || ort.markenlaenge > 0 || ausrichtung != null) {
        val ersteZeile = with(stil.dichte) { einzugDp.dp.toSp().value }
        // Die Marke hängt: Folgezeilen beginnen unter dem Text, nicht unter ihr.
        val haengend = ort.markenlaenge * stil.schrift * MARKENBREITE
        puffer.addStyle(
            ParagraphStyle(
                textAlign = ausrichtung ?: TextAlign.Unspecified,
                textIndent = TextIndent(firstLine = ersteZeile.sp, restLine = (ersteZeile + haengend).sp),
            ),
            anfang,
            ende,
        )
    }
    val faktor = faktor(block.art, block.groesse)
    if (faktor != null) {
        puffer.addStyle(
            SpanStyle(
                fontSize = faktor.em,
                fontWeight = if (block.art is Blockart.Ueberschrift) FontWeight.Bold else null,
            ),
            anfang,
            ende,
        )
    }
}

/** Ungefähre Breite eines Zeichens der Marke, in Schriftgrößen. */
private const val MARKENBREITE = 0.55f

private fun laeufeDarstellen(
    puffer: TextFieldBuffer,
    formtext: Formtext,
    ort: Zeile,
    stil: Feldstil,
    bilder: MutableList<Pair<Int, Inlinebild>>,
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
    bild: Inlinebild,
    breiteDp: Float,
    masse: (String) -> Pair<Int, Int>?,
): Pair<Float, Float> {
    val datei = if (bild.breite == 0u || bild.hoehe == 0u) masse(bild.contentId) else null
    val breite = (datei?.first?.toFloat() ?: bild.breite.toFloat()).coerceAtLeast(1f)
    val hoehe = (datei?.second?.toFloat() ?: bild.hoehe.toFloat()).coerceAtLeast(1f)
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
    bild: Inlinebild,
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
