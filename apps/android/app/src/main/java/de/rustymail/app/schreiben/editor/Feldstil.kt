package de.rustymail.app.schreiben.editor

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.TextUnit

/** Was die Darstellung vom Bildschirm wissen muss. */
data class Feldstil(
    /** Grundschrift in sp. */
    val schrift: Float,
    /** Zeilenhöhe der Grundschrift; gilt für jeden Absatz ohne Bild. */
    val zeilenhoehe: TextUnit = TextUnit.Unspecified,
    val dichte: Density,
    val verweisfarbe: Color,
    val markenfarbe: Color,
    val textfarbe: Color,
    val dunkel: Boolean,
    /** Behind a gap the assistant left. */
    val gapColor: Color = Color.Transparent,
    /** So breit ist das Feld, in dp — breitere Bilder werden kleiner gezeigt. */
    val breiteDp: Float,
    /** Breite und Höhe einer Bilddatei, für Bilder ohne Größenangabe. */
    val bildmasse: (String) -> Pair<Int, Int>? = { null },
)
