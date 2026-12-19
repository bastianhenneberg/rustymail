package de.rustymail.app.lesen

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.lifecycle.compose.collectAsStateWithLifecycle

/**
 * Eine HTML-Mail im Gespräch so, wie der Absender sie gemeint hat: randlos,
 * so hoch wie die Mail. Fremde Bilder erst nach Zustimmung ([Bilderleiste]).
 *
 * [versagt]: Der Zeichenprozess stirbt an dieser Mail immer wieder.
 */
@Composable
internal fun Originalblatt(
    html: String,
    nachrichtId: String,
    bilder: Bilderquelle,
    versagt: () -> Unit,
    verweis: (String) -> Unit,
) {
    val erlaubt by bilder.erlaubt.collectAsStateWithLifecycle()
    val fremdeErlaubt = nachrichtId in erlaubt
    val hatFremdes = remember(html) { Abschottung.hatFremdes(html) }
    val dokument = remember(html, fremdeErlaubt) { Abschottung.dokument(html, fremdeErlaubt) }
    val dunkel = MaterialTheme.colorScheme.surface.luminance() < HALB
    // Aus dem Bild gerollt, baut die Liste das Blatt ab und später neu. Bis die
    // Mail wieder steht, hält ihre letzte Höhe den Platz, sonst springt das Gespräch.
    var hoehe by rememberSaveable { mutableIntStateOf(0) }
    var abstuerze by remember { mutableIntStateOf(0) }
    Column {
        if (hatFremdes) Bilderleiste(nachrichtId, bilder)
        key(abstuerze) {
            var steht by remember { mutableStateOf(false) }
            val platz = if (steht) 0 else hoehe.coerceAtMost(HOECHSTER_PLATZ)
            Blatt(
                dokument,
                dunkel,
                rollt = false,
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = with(LocalDensity.current) { platz.toDp() })
                    .onSizeChanged { if (steht) hoehe = it.height },
            ) {
                Wand(
                    anfrage = { bilder.anfrage(nachrichtId, it) },
                    fertig = { steht = true },
                    abgestuerzt = { if (++abstuerze >= VERSUCHE) versagt() },
                    verweis = verweis,
                )
            }
        }
    }
}

private const val HALB = 0.5f

/** So oft bekommt eine Mail ein neues Blatt, danach zeigt die App sie schlicht. */
private const val VERSUCHE = 3

/** Compose kann eine Mindesthöhe nur bis etwa 262.000 Pixel ausdrücken. */
private const val HOECHSTER_PLATZ = 200_000
