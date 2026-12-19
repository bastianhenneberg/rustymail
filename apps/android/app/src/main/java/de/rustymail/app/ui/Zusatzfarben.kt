package de.rustymail.app.ui

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.SpanStyle

/** Farben mit einer Bedeutung, für die Material 3 keine eigene Rolle hat. */
internal data class Zusatzfarben(
    /** Der Knopf, um den es auf dem Bildschirm geht. */
    val hauptknopf: Color,
    val aufHauptknopf: Color,
    /** „Senden“ in der Kopfleiste; ohne Angabe ein Symbol wie die daneben. */
    val senden: Color?,
    /** Der Punkt vor einer ungelesenen Mail. */
    val ungelesen: Color,
    /** Wie viele Mails ungelesen sind. */
    val zaehler: Color,
    val aufZaehler: Color,
    val stern: Color,
    val verweis: Color,
    val erfolg: Color,
    /** Wo der Suchbegriff steht, zusätzlich zur fetten Schrift. */
    val treffer: SpanStyle,
)

/** Leer heißt „Standard“: Dann folgt alles den Rollen von Material. */
internal val LocalZusatzfarben = staticCompositionLocalOf<Zusatzfarben?> { null }

internal val zusatzfarben: Zusatzfarben
    @Composable @ReadOnlyComposable
    get() = LocalZusatzfarben.current ?: zusatzfarben(MaterialTheme.colorScheme)

/** „Standard“. */
internal fun zusatzfarben(farben: ColorScheme) =
    Zusatzfarben(
        hauptknopf = farben.primary,
        aufHauptknopf = farben.onPrimary,
        senden = null,
        ungelesen = farben.primary,
        zaehler = farben.error,
        aufZaehler = farben.onError,
        stern = farben.primary,
        verweis = farben.primary,
        erfolg = farben.primary,
        treffer = SpanStyle(color = farben.primary),
    )

/** „Bienenstock“. */
internal fun zusatzfarben(farben: Bienenstock) =
    Zusatzfarben(
        hauptknopf = farben.honig,
        aufHauptknopf = farben.aufHonig,
        senden = farben.honig,
        ungelesen = farben.ungelesen,
        zaehler = farben.honig,
        aufZaehler = farben.aufHonig,
        stern = farben.warnung,
        verweis = farben.verweis,
        erfolg = farben.erfolg,
        // In voller Schriftfarbe: Im Ausschnitt ist der Text gedämpft und hielte den Kontrast nicht.
        treffer = SpanStyle(color = farben.text, background = farben.warnung.copy(alpha = TREFFERGRUND)),
    )

/** So kräftig wie am Desktop. */
private const val TREFFERGRUND = 0.28f
