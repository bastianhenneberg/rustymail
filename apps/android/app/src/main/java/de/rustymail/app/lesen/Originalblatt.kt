package de.rustymail.app.lesen

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle

/**
 * Eine HTML-Mail im Gespräch so, wie der Absender sie gemeint hat: randlos,
 * so hoch wie die Mail. Fremde Bilder erst nach Zustimmung ([ViewPanel]).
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
    val dokument = remember(html, fremdeErlaubt) { Abschottung.dokument(html, fremdeErlaubt) }
    val hasDarkVersion = remember(html) { Abschottung.hasDarkVersion(html) }
    val dunkel = hasDarkVersion && MaterialTheme.colorScheme.surface.luminance() < HALB
    // Aus dem Bild gerollt, baut die Liste das Blatt ab und später neu. Bis die
    // Mail wieder steht, hält ihre letzte Höhe den Platz, sonst springt das Gespräch.
    var hoehe by rememberSaveable { mutableIntStateOf(0) }
    var abstuerze by remember { mutableIntStateOf(0) }
    // The WebView takes light or dark once, so a change needs a new sheet: Unfolding
    // the history can bring the dark version along.
    key(abstuerze, dunkel) {
        var steht by remember { mutableStateOf(false) }
        var visible by remember { mutableStateOf(false) }
        val platz = if (steht) 0 else hoehe.coerceAtMost(HOECHSTER_PLATZ)
        Box(Modifier.fillMaxWidth(), Alignment.TopCenter) {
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
                    fertig = {
                        steht = true
                        visible = true
                    },
                    visible = { visible = true },
                    abgestuerzt = { if (++abstuerze >= VERSUCHE) versagt() },
                    verweis = verweis,
                )
            }
            // Until the WebView has started there is nothing to see; without a sign
            // the mail looks empty, in dark mode black. As on iOS (#2028).
            if (!visible) CircularProgressIndicator(Modifier.padding(24.dp).testTag("originalLoading"))
        }
    }
}

private const val HALB = 0.5f

/** So oft bekommt eine Mail ein neues Blatt, danach zeigt die App sie schlicht. */
private const val VERSUCHE = 3

/** Compose kann eine Mindesthöhe nur bis etwa 262.000 Pixel ausdrücken. */
private const val HOECHSTER_PLATZ = 200_000
