package de.rustymail.app.ui

import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxDefaults
import androidx.compose.material3.SwipeToDismissBoxState
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier

/**
 * Die Leiste unten, auf jedem Bildschirm dieselbe (#11656): Sie hat ein X, lässt
 * sich zur Seite wischen und geht von selbst. Wischen zählt wie das X.
 */
@Composable
fun Meldungsleiste(
    leiste: SnackbarHostState,
    modifier: Modifier = Modifier,
) {
    SnackbarHost(leiste, modifier) { daten ->
        val schwelle = SwipeToDismissBoxDefaults.positionalThreshold
        // Je Meldung ein eigener Stand: Die nächste käme sonst schon weggewischt an.
        val stand = remember(daten) { SwipeToDismissBoxState(SwipeToDismissBoxValue.Settled, schwelle) }
        SwipeToDismissBox(state = stand, backgroundContent = {}, onDismiss = { daten.dismiss() }) {
            Snackbar(daten)
        }
    }
}

/**
 * Zeigt [text] und wartet, bis die Leiste wieder weg ist. Die Dauer steht hier
 * ausdrücklich: Mit einer Aktion bliebe sie bei Material sonst für immer stehen.
 */
suspend fun SnackbarHostState.melden(
    text: String,
    aktion: String? = null,
    dauer: SnackbarDuration = dauerFuer(text, aktion),
): SnackbarResult =
    showSnackbar(
        text,
        actionLabel = aktion,
        withDismissAction = true,
        duration = dauer,
    )

/** Four seconds are enough for a few words, not for two sentences. */
private fun dauerFuer(
    text: String,
    aktion: String?,
) = if (aktion == null && text.length <= A_FEW_WORDS) SnackbarDuration.Short else SnackbarDuration.Long

private const val A_FEW_WORDS = 60
