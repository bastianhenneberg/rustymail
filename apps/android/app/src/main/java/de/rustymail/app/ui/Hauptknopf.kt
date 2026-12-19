package de.rustymail.app.ui

import androidx.compose.foundation.layout.RowScope
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier

/** Der gefüllte Knopf, um den es auf dem Bildschirm geht. */
@Composable
internal fun Hauptknopf(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    inhalt: @Composable RowScope.() -> Unit,
) {
    Button(
        onClick = onClick,
        modifier = modifier,
        enabled = enabled,
        colors =
            ButtonDefaults.buttonColors(
                containerColor = zusatzfarben.hauptknopf,
                contentColor = zusatzfarben.aufHauptknopf,
            ),
        content = inhalt,
    )
}
