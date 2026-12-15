package de.rustymail.app.schreiben.editor

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Density

/** Was die Darstellung vom Bildschirm wissen muss. */
data class Feldstil(
    /** Grundschrift in sp. */
    val schrift: Float,
    val dichte: Density,
    val verweisfarbe: Color,
    val markenfarbe: Color,
    val textfarbe: Color,
    val dunkel: Boolean,
    /** So breit ist das Feld, in dp — breitere Bilder werden kleiner gezeigt. */
    val breiteDp: Float,
    /** Breite und Höhe einer Bilddatei, für Bilder ohne Größenangabe. */
    val bildmasse: (String) -> Pair<Int, Int>? = { null },
)
