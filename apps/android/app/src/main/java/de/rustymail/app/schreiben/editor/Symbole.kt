package de.rustymail.app.schreiben.editor

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathBuilder
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

/**
 * Die Symbole der Werkzeugleiste. material-icons-core hat keine
 * Format-Symbole, und für ein Dutzend Striche lohnt keine Abhängigkeit —
 * also hier gezeichnet, als Linien auf 24 × 24 wie die Material-Symbole.
 */
internal object Symbole {
    /** Das Raster der Material-Symbole. */
    private const val RASTER = 24f

    /** Ein Punkt ist ein Strich dieser Länge — mit runden Enden sieht er rund aus. */
    private const val PUNKT = 0.1f

    /** [name] is the vector's own name, never shown: what a person hears is the button's description. */
    private fun symbol(
        name: String,
        striche: PathBuilder.() -> Unit,
    ): ImageVector =
        ImageVector
            .Builder(name, RASTER.dp, RASTER.dp, RASTER, RASTER)
            .path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 2f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
                pathBuilder = striche,
            ).build()

    private fun PathBuilder.linie(
        x1: Float,
        y1: Float,
        x2: Float,
        y2: Float,
    ) {
        moveTo(x1, y1)
        lineTo(x2, y2)
    }

    private fun PathBuilder.punkt(
        x: Float,
        y: Float,
    ) {
        moveTo(x, y)
        lineTo(x + PUNKT, y)
    }

    val rueckgaengig =
        symbol("Undo") {
            moveTo(9f, 14f)
            lineTo(4f, 9f)
            lineTo(9f, 4f)
            moveTo(4f, 9f)
            lineTo(14f, 9f)
            curveTo(17.5f, 9f, 20f, 11.5f, 20f, 14.5f)
            curveTo(20f, 17.5f, 17.5f, 20f, 14f, 20f)
            lineTo(10f, 20f)
        }

    val wiederholen =
        symbol("Redo") {
            moveTo(15f, 14f)
            lineTo(20f, 9f)
            lineTo(15f, 4f)
            moveTo(20f, 9f)
            lineTo(10f, 9f)
            curveTo(6.5f, 9f, 4f, 11.5f, 4f, 14.5f)
            curveTo(4f, 17.5f, 6.5f, 20f, 10f, 20f)
            lineTo(14f, 20f)
        }

    val aufzaehlung =
        symbol("BulletedList") {
            for (y in listOf(6f, 12f, 18f)) {
                punkt(4.5f, y)
                linie(9f, y, 20f, y)
            }
        }

    val nummeriert =
        symbol("NumberedList") {
            // 1
            linie(3.5f, 4.5f, 5f, 3.5f)
            linie(5f, 3.5f, 5f, 8.5f)
            // 2
            moveTo(3.5f, 11f)
            curveTo(3.5f, 9.5f, 6.5f, 9.5f, 6.5f, 11f)
            lineTo(3.5f, 14.5f)
            lineTo(6.5f, 14.5f)
            // 3
            moveTo(3.5f, 16f)
            lineTo(6.5f, 16f)
            lineTo(4.8f, 18f)
            curveTo(7f, 18f, 7f, 21f, 3.5f, 20.5f)
            for (y in listOf(6f, 12f, 18f)) linie(10f, y, 20f, y)
        }

    val einruecken =
        symbol("Indent") {
            linie(4f, 5f, 20f, 5f)
            linie(11f, 10f, 20f, 10f)
            linie(11f, 14f, 20f, 14f)
            linie(4f, 19f, 20f, 19f)
            moveTo(4f, 9f)
            lineTo(7f, 12f)
            lineTo(4f, 15f)
        }

    val ausruecken =
        symbol("Outdent") {
            linie(4f, 5f, 20f, 5f)
            linie(11f, 10f, 20f, 10f)
            linie(11f, 14f, 20f, 14f)
            linie(4f, 19f, 20f, 19f)
            moveTo(7f, 9f)
            lineTo(4f, 12f)
            lineTo(7f, 15f)
        }

    val zitat =
        symbol("Quote") {
            linie(5f, 4f, 5f, 20f)
            linie(9f, 7f, 20f, 7f)
            linie(9f, 12f, 20f, 12f)
            linie(9f, 17f, 16f, 17f)
        }

    val verweis =
        symbol("Link") {
            moveTo(10f, 14f)
            lineTo(14f, 10f)
            moveTo(11f, 7f)
            lineTo(13f, 5f)
            curveTo(15f, 3f, 21f, 9f, 19f, 11f)
            lineTo(17f, 13f)
            moveTo(13f, 17f)
            lineTo(11f, 19f)
            curveTo(9f, 21f, 3f, 15f, 5f, 13f)
            lineTo(7f, 11f)
        }

    val bild =
        symbol("Image") {
            moveTo(4f, 5f)
            lineTo(20f, 5f)
            lineTo(20f, 19f)
            lineTo(4f, 19f)
            close()
            moveTo(4f, 16f)
            lineTo(9f, 11f)
            lineTo(13f, 15f)
            lineTo(15f, 13f)
            lineTo(20f, 18f)
            punkt(15f, 9f)
        }

    val formatWeg =
        symbol("ClearFormatting") {
            linie(5f, 5f, 17f, 5f)
            linie(11f, 5f, 8f, 19f)
            linie(14f, 14f, 20f, 20f)
            linie(20f, 14f, 14f, 20f)
        }

    private val AUSRICHTUNG_ZEILEN = floatArrayOf(5f, 10f, 15f, 20f)

    fun ausrichtung(wo: Int): ImageVector =
        symbol("Alignment$wo") {
            for ((i, y) in AUSRICHTUNG_ZEILEN.withIndex()) {
                val lang = if (i % 2 == 0) 16f else 10f
                val anfang =
                    when (wo) {
                        0 -> 4f
                        1 -> 12f - lang / 2
                        else -> 20f - lang
                    }
                linie(anfang, y, anfang + lang, y)
            }
        }
}
