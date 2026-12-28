package de.rustymail.app.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * Die Symbole, die `material-icons-core` nicht hat. Die Pfade sind die der
 * Material-Symbole (Apache 2.0); die erweiterte Sammlung wäre dafür eine
 * Abhängigkeit mit Tausenden Symbolen.
 */
object Symbole {
    // i18n: keep-start — names of vector images, never shown
    val Archiv: ImageVector by lazy {
        symbol(
            "Archiv",
            "M20.54,5.23l-1.39,-1.68C18.88,3.21 18.47,3 18,3H6c-0.47,0 -0.88,0.21 -1.16,0.55L3.46,5.23" +
                "C3.17,5.57 3,6.02 3,6.5V19c0,1.1 0.89,2 2,2h14c1.1,0 2,-0.9 2,-2V6.5" +
                "c0,-0.48 -0.17,-0.93 -0.46,-1.27z" +
                "M12,17.5L6.5,12H10v-2h4v2h3.5L12,17.5zM5.12,5l0.81,-1h12l0.94,1H5.12z",
        )
    }

    val Wecker: ImageVector by lazy {
        symbol(
            "Wecker",
            "M11.99,2C6.47,2 2,6.48 2,12s4.47,10 9.99,10C17.52,22 22,17.52 22,12S17.52,2 11.99,2z" +
                "M12,20c-4.42,0 -8,-3.58 -8,-8s3.58,-8 8,-8 8,3.58 8,8 -3.58,8 -8,8z" +
                "M12.5,7H11v6l5.25,3.15 0.75,-1.23 -4.5,-2.67z",
        )
    }

    val Ordner: ImageVector by lazy {
        symbol(
            "Ordner",
            "M10,4H4c-1.1,0 -1.99,0.9 -1.99,2L2,18c0,1.1 0.9,2 2,2h16c1.1,0 2,-0.9 2,-2V8" +
                "c0,-1.1 -0.9,-2 -2,-2h-8l-2,-2z",
        )
    }

    val Antworten: ImageVector by lazy {
        symbol("Antworten", "M10,9V5l-7,7 7,7v-4.1c5,0 8.5,1.6 11,5.1 -1,-5 -4,-10 -11,-11z")
    }

    val AllenAntworten: ImageVector by lazy {
        symbol(
            "AllenAntworten",
            "M7,8V5l-7,7 7,7v-3l-4,-4 4,-4z" +
                "M13,9V5l-7,7 7,7v-4.1c5,0 8.5,1.6 11,5.1 -1,-5 -4,-10 -11,-11z",
        )
    }

    val Anhang: ImageVector by lazy {
        symbol(
            "Anhang",
            "M16.5,6v11.5c0,2.21 -1.79,4 -4,4s-4,-1.79 -4,-4V5c0,-1.38 1.12,-2.5 2.5,-2.5s2.5,1.12 2.5,2.5" +
                "v10.5c0,0.55 -0.45,1 -1,1s-1,-0.45 -1,-1V6H10v9.5c0,1.38 1.12,2.5 2.5,2.5s2.5,-1.12 2.5,-2.5V5" +
                "c0,-2.21 -1.79,-4 -4,-4S7,2.79 7,5v12.5c0,3.04 2.46,5.5 5.5,5.5s5.5,-2.46 5.5,-5.5V6h-1.5z",
        )
    }

    val Filtern: ImageVector by lazy { symbol("Filtern", "M10,18h4v-2h-4v2zM3,6v2h18V6H3zM6,13h12v-2H6v2z") }

    val Weiterleiten: ImageVector by lazy { symbol("Weiterleiten", "M12,8V4l8,8 -8,8v-4H4V8z") }

    /** Take the flag away. */
    val StarOutline: ImageVector by lazy {
        symbol(
            "StarOutline",
            "M22,9.24l-7.19,-0.62L12,2 9.19,8.63 2,9.24l5.46,4.73L5.82,21 12,17.27 18.18,21l-1.63,-7.03L22,9.24z" +
                "M12,15.4l-3.76,2.27 1,-4.28 -3.32,-2.88 4.38,-0.38L12,6.1l1.71,4.04 4.38,0.38 -3.32,2.88 1,4.28" +
                "L12,15.4z",
        )
    }

    val Spam: ImageVector by lazy {
        symbol(
            "Spam",
            "M15.73,3H8.27L3,8.27v7.46L8.27,21h7.46L21,15.73V8.27L15.73,3z" +
                "M19,14.9L14.9,19H9.1L5,14.9V9.1L9.1,5h5.8L19,9.1v5.8z" +
                "M12,15m-1.1,0a1.1,1.1 0,1 1,2.2 0a1.1,1.1 0,1 1,-2.2 0M11,7h2v6h-2z",
        )
    }

    /** The assistant. */
    val Sparkles: ImageVector by lazy {
        symbol(
            "Sparkles",
            "M19,9l1.25,-2.75L23,5l-2.75,-1.25L19,1l-1.25,2.75L15,5l2.75,1.25L19,9z" +
                "M11.5,9.5L9,4 6.5,9.5 1,12l5.5,2.5L9,20l2.5,-5.5L17,12l-5.5,-2.5z" +
                "M19,15l-1.25,2.75L15,19l2.75,1.25L19,23l1.25,-2.75L23,19l-2.75,-1.25L19,15z",
        )
    }

    // i18n: keep-end

    /** Material-Symbole sind auf 24 × 24 gezeichnet. */
    private const val KANTE = 24

    private fun symbol(
        name: String,
        pfad: String,
    ): ImageVector =
        ImageVector
            .Builder(name, KANTE.dp, KANTE.dp, KANTE.toFloat(), KANTE.toFloat())
            .addPath(addPathNodes(pfad), fill = SolidColor(Color.Black))
            .build()
}
