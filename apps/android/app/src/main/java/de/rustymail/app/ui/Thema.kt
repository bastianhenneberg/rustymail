package de.rustymail.app.ui

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext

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
 * Hell oder dunkel wie das System. Ab Android 12 in den Farben des
 * Hintergrundbilds, davor in den eigenen.
 */
@Composable
fun RustyMailThema(
    dunkel: Boolean = isSystemInDarkTheme(),
    inhalt: @Composable () -> Unit,
) {
    val farben =
        when {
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
    MaterialTheme(colorScheme = farben, content = inhalt)
}
