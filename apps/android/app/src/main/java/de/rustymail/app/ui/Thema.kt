package de.rustymail.app.ui

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.platform.LocalContext
import de.rustymail.app.kern.Farbschema

private val Hell =
    lightColorScheme(
        primary = Color(0xFF8A4A24),
        onPrimary = Color.White,
        primaryContainer = Color(0xFFFFDBC9),
        onPrimaryContainer = Color(0xFF331200),
        secondaryContainer = Color(0xFFF5DED3),
    )

private val Dunkel =
    darkColorScheme(
        primary = Color(0xFFFFB68F),
        onPrimary = Color(0xFF522300),
        primaryContainer = Color(0xFF6E3410),
        onPrimaryContainer = Color(0xFFFFDBC9),
        secondaryContainer = Color(0xFF5C4033),
    )

/**
 * „Bienenstock“ in den Rollen von Material 3: Honig heißt „hier handeln, hier
 * bist du, das ist neu“, Orange „gemerkt oder Achtung“, Rot „Fehler“. Was
 * Material nicht kennt, steht in [Zusatzfarben].
 *
 * `primary` ist die Akzentschrift, nicht Honig: Material schreibt damit auch
 * (Textknöpfe, Überschriften), und Honig auf Weiß ist nicht lesbar.
 */
internal fun bienenstock(dunkel: Boolean): ColorScheme {
    val farben = if (dunkel) Bienenstock.Dunkel else Bienenstock.Hell
    // Meldungen unten stehen auf der jeweils anderen Seite, wie bei Material üblich.
    val gegenueber = if (dunkel) Bienenstock.Hell else Bienenstock.Dunkel
    // Deckend, sonst schiene unter einer gewählten Zeile durch, was darunter liegt.
    val auswahl = farben.auswahl.compositeOver(farben.grund)
    return (if (dunkel) darkColorScheme() else lightColorScheme()).copy(
        primary = farben.akzentschrift,
        onPrimary = farben.grund,
        primaryContainer = farben.honig,
        onPrimaryContainer = farben.aufHonig,
        inversePrimary = gegenueber.akzentschrift,
        secondary = farben.gedaempft,
        onSecondary = farben.grund,
        secondaryContainer = auswahl,
        onSecondaryContainer = farben.text,
        tertiary = farben.warnung,
        onTertiary = farben.grund,
        tertiaryContainer = auswahl,
        onTertiaryContainer = farben.text,
        background = farben.grund,
        onBackground = farben.text,
        surface = farben.grund,
        onSurface = farben.text,
        surfaceVariant = farben.flaeche,
        onSurfaceVariant = farben.gedaempft,
        surfaceTint = farben.akzentschrift,
        inverseSurface = gegenueber.flaeche,
        inverseOnSurface = gegenueber.text,
        error = farben.fehler,
        onError = farben.grund,
        errorContainer = farben.fehler.copy(alpha = ROTER_GRUND).compositeOver(farben.grund),
        onErrorContainer = farben.fehler,
        outline = farben.gedaempft,
        outlineVariant = farben.linie,
        surfaceBright = farben.grund,
        surfaceDim = farben.flaeche,
        surfaceContainerLowest = farben.grund,
        surfaceContainerLow = farben.flaeche,
        surfaceContainer = farben.flaeche,
        surfaceContainerHigh = farben.flaeche,
        surfaceContainerHighest = farben.unterZeiger,
    )
}

/** So kräftig wie am Desktop. */
private const val ROTER_GRUND = 0.12f

/**
 * Hell oder dunkel wie das System. „Standard“ ab Android 12 in den Farben des
 * Hintergrundbilds, davor in den eigenen; „Bienenstock“ überall gleich.
 */
@Composable
fun RustyMailThema(
    dunkel: Boolean = isSystemInDarkTheme(),
    farbschema: Farbschema = Farbschema.STANDARD,
    inhalt: @Composable () -> Unit,
) {
    val farben =
        when {
            farbschema == Farbschema.BIENENSTOCK -> {
                bienenstock(dunkel)
            }

            Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> {
                val kontext = LocalContext.current
                if (dunkel) dynamicDarkColorScheme(kontext) else dynamicLightColorScheme(kontext)
            }

            dunkel -> {
                Dunkel
            }

            else -> {
                Hell
            }
        }
    val eigene = if (dunkel) Bienenstock.Dunkel else Bienenstock.Hell
    MaterialTheme(colorScheme = farben) {
        // Für beide dieselbe Schachtelung: Ein Wechsel baut den Bildschirm sonst neu auf.
        val istBienenstock = farbschema == Farbschema.BIENENSTOCK
        CompositionLocalProvider(
            LocalZusatzfarben provides if (istBienenstock) zusatzfarben(eigene) else null,
            LocalTextSelectionColors provides
                if (istBienenstock) {
                    TextSelectionColors(handleColor = eigene.marke, backgroundColor = eigene.markierung)
                } else {
                    LocalTextSelectionColors.current
                },
            content = inhalt,
        )
    }
}
