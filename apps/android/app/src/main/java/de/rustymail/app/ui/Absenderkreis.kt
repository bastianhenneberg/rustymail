package de.rustymail.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Person
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.rustymail.kern.Absenderbild

/**
 * Der Kreis vor einer Mailzeile: die Initialen des Absenders, bei einer gewählten Zeile ein Haken.
 * Initialen und Farbe rechnet der Kern; ohne Bild steht eine Person darin.
 *
 * Für Vorleseprogramme unsichtbar: Der Name steht daneben, und „LS“ davor wäre nur im Weg.
 */
@Composable
internal fun Absenderkreis(
    bild: Absenderbild?,
    gewaehlt: Boolean = false,
    size: Dp = KREIS,
    ring: Color? = null,
) {
    val farben = MaterialTheme.colorScheme
    val (grund, schrift) =
        when {
            gewaehlt -> farben.primary to farben.onPrimary
            bild != null -> deckend(bild.farbe) to deckend(bild.schrift)
            else -> farben.surfaceVariant to farben.onSurfaceVariant
        }
    Box(
        Modifier
            .size(size)
            .background(grund, CircleShape)
            .then(ring?.let { Modifier.border(RING, it, CircleShape) } ?: Modifier)
            .clearAndSetSemantics {},
        contentAlignment = Alignment.Center,
    ) {
        when {
            gewaehlt -> {
                Icon(Icons.Filled.Check, contentDescription = null, tint = schrift)
            }

            bild != null -> {
                // In dp: Der Kreis wächst nicht mit der Schriftgröße des Systems.
                val groesse = with(LocalDensity.current) { (size * INITIALEN).toSp() }
                Text(bild.initialen, color = schrift, fontSize = groesse, fontWeight = FontWeight.Medium, maxLines = 1)
            }

            else -> {
                Icon(Icons.Filled.Person, contentDescription = null, tint = schrift)
            }
        }
    }
}

/** 0xRRGGBB aus dem Kern. */
internal fun deckend(rgb: UInt) = Color(DECKKRAFT or rgb.toLong())

private const val DECKKRAFT = 0xFF000000L
private val KREIS = 40.dp

/** The initials take this share of the circle: 16 dp in the list's 40 dp. */
private const val INITIALEN = 0.4f
private val RING = 2.dp
