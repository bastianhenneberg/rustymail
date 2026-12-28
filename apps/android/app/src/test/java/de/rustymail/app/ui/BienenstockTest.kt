package de.rustymail.app.ui

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.material3.surfaceColorAtElevation
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Die Zuordnung von „Bienenstock“ zu Material 3, ohne Bildschirm. */
class BienenstockTest {
    private fun kontrast(
        vorn: Color,
        hinten: Color,
    ): Float {
        val (dunkler, heller) = listOf(vorn.compositeOver(hinten).luminance(), hinten.luminance()).sorted()
        return (heller + 0.05f) / (dunkler + 0.05f)
    }

    /** Schrift 4,5:1 auf jeder Fläche, auf der sie steht (WCAG AA); Rahmen und Punkte 3:1. */
    @Test
    fun jedes_paar_haelt_den_kontrast() {
        for (dunkel in listOf(false, true)) {
            val f = bienenstock(dunkel)
            val z = zusatzfarben(if (dunkel) Bienenstock.Dunkel else Bienenstock.Hell)
            val flaechen =
                mapOf(
                    "Grund" to f.surface,
                    "Schublade, Dialog, Menü" to f.surfaceContainerHigh,
                    "kräftige Fläche" to f.surfaceContainerHighest,
                    "Werkzeugleiste" to f.surfaceColorAtElevation(3.dp),
                    "gewählt" to f.secondaryContainer,
                )
            val schriften =
                mapOf(
                    "Text" to f.onSurface,
                    "gedämpft" to f.onSurfaceVariant,
                    "Akzent" to f.primary,
                    "Schlummern" to f.tertiary,
                    "Stern" to z.stern,
                    "Verweis" to z.verweis,
                    "Erfolg" to z.erfolg,
                    "Fehler" to f.error,
                )
            for ((schrift, vorn) in schriften) {
                for ((flaeche, hinten) in flaechen) pruefen(dunkel, "$schrift auf $flaeche", vorn, hinten)
            }
            paare(f, z).forEach { (name, paar) -> pruefen(dunkel, name, paar.first, paar.second) }
            for ((flaeche, hinten) in flaechen) {
                pruefen(dunkel, "Rahmen auf $flaeche", f.outline, hinten, 3f)
                pruefen(dunkel, "Punkt auf $flaeche", z.ungelesen, hinten, 3f)
            }
        }
    }

    private fun paare(
        f: ColorScheme,
        z: Zusatzfarben,
    ): Map<String, Pair<Color, Color>> {
        val treffer = { grund: Color -> z.treffer.color to z.treffer.background.compositeOver(grund) }
        return mapOf(
            "Hauptknopf" to (z.aufHauptknopf to z.hauptknopf),
            "Senden" to (z.aufHauptknopf to checkNotNull(z.senden)),
            "Zähler" to (z.aufZaehler to z.zaehler),
            "Schreiben" to (f.onPrimaryContainer to f.primaryContainer),
            "Schalter, gewählter Tag" to (f.onPrimary to f.primary),
            "auf Fehler" to (f.onError to f.error),
            "Fehler auf rotem Grund" to (f.onErrorContainer to f.errorContainer),
            "Archivieren beim Wischen" to (z.swipe.archive.on to z.swipe.archive.ground),
            "Gelesen beim Wischen" to (z.swipe.seen.on to z.swipe.seen.ground),
            "Löschen beim Wischen" to (z.swipe.delete.on to z.swipe.delete.ground),
            "Markieren beim Wischen" to (z.swipe.flag.on to z.swipe.flag.ground),
            "Meldung" to (f.inverseOnSurface to f.inverseSurface),
            "Rückgängig" to (f.inversePrimary to f.inverseSurface),
            "Suchtreffer" to treffer(f.surface),
        )
    }

    private fun pruefen(
        dunkel: Boolean,
        name: String,
        vorn: Color,
        hinten: Color,
        mindestens: Float = 4.5f,
    ) {
        val wert = kontrast(vorn, hinten)
        val zeile = "${if (dunkel) "dunkel" else "hell"} | $name | $wert"
        println(zeile)
        assertTrue(zeile, wert >= mindestens)
    }

    /** Eine vergessene Rolle fiele still auf das Lila von Material zurück. */
    @Test
    fun keine_rolle_bleibt_beim_lila_von_material() {
        for ((unser, vorgabe) in listOf(
            bienenstock(false) to lightColorScheme(),
            bienenstock(true) to darkColorScheme(),
        )) {
            val lila = farben(vorgabe).filterKeys { "Fixed" !in it && "crim" !in it }
            assertTrue("Rollen gelesen", lila.size > 30)
            val geblieben = farben(unser).filter { (rolle, farbe) -> lila[rolle] == farbe && farbe != Color.White }
            assertEquals(emptyMap<String, Color>(), geblieben)
        }
    }

    /** Alle Rollen nach Namen; Color ist zur Laufzeit ein Long. */
    private fun farben(schema: ColorScheme): Map<String, Color> =
        ColorScheme::class.java.methods
            .filter { it.name.startsWith("get") && it.parameterCount == 0 && it.returnType == Long::class.java }
            .associate { it.name.substringBefore('-') to Color((it.invoke(schema) as Long).toULong()) }

    @Test
    fun honig_ist_flaeche_und_im_hellen_nie_schrift() {
        for (dunkel in listOf(false, true)) {
            val satz = if (dunkel) Bienenstock.Dunkel else Bienenstock.Hell
            val z = zusatzfarben(satz)
            assertEquals(List(3) { satz.honig }, listOf(z.hauptknopf, z.zaehler, bienenstock(dunkel).primaryContainer))
            assertEquals(satz.akzentschrift, bienenstock(dunkel).primary)
        }
        assertTrue(Bienenstock.Hell.honig != bienenstock(false).primary)
    }
}
