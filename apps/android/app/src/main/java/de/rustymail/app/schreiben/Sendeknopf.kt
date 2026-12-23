package de.rustymail.app.schreiben

import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.app.ui.zusatzfarben

/** „Senden“ in der Kopfleiste; in „Bienenstock“ auf Honig wie am Desktop. */
@Composable
internal fun Sendeknopf(
    frei: Boolean,
    laeuft: Boolean,
    senden: () -> Unit,
) {
    val grund = zusatzfarben.senden
    val farben =
        if (grund == null) {
            IconButtonDefaults.iconButtonColors()
        } else {
            IconButtonDefaults.iconButtonColors(
                containerColor = grund,
                contentColor = zusatzfarben.aufHauptknopf,
                // Ohne Fläche steht das Symbol auf der Kopfleiste, nicht auf Honig.
                disabledContentColor = LocalContentColor.current.copy(alpha = GESPERRT),
            )
        }
    IconButton(onClick = senden, enabled = frei, colors = farben) {
        if (laeuft) {
            CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
        } else {
            Icon(Icons.AutoMirrored.Filled.Send, contentDescription = stringResource(R.string.send))
        }
    }
}

/** Deckkraft gesperrter Symbole in Material 3. */
private const val GESPERRT = 0.38f
