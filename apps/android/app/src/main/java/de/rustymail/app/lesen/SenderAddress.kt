package de.rustymail.app.lesen

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.platform.ViewConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import de.rustymail.app.R

/** The [name] of a sender. A tap shows the whole [address] over the page; the header stays as it is (#2057). */
@Composable
internal fun SenderAddress(
    address: String,
    name: @Composable () -> Unit,
) {
    var shown by remember { mutableStateOf(false) }
    val platform = LocalViewConfiguration.current
    val exact = remember(platform) { ExactTouch(platform) }
    CompositionLocalProvider(LocalViewConfiguration provides exact) {
        Box(Modifier.clickable(onClickLabel = stringResource(R.string.show_address)) { shown = true }) {
            name()
            DropdownMenu(expanded = shown, onDismissRequest = { shown = false }) {
                Text(
                    address,
                    style = MaterialTheme.typography.bodyLarge,
                    // A long address breaks instead of filling the screen from edge to edge.
                    modifier = Modifier.widthIn(max = MENU_WIDTH).padding(horizontal = 16.dp, vertical = 8.dp),
                )
            }
        }
    }
}

/** Compose would stretch the name to 48 dp, over the line of the recipients, which folds the message. */
private class ExactTouch(
    platform: ViewConfiguration,
) : ViewConfiguration by platform {
    override val minimumTouchTargetSize = DpSize.Zero
}

/** The widest menu of Material. */
private val MENU_WIDTH = 280.dp
