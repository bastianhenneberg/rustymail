package de.rustymail.app.ui

import androidx.compose.material3.Typography
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.text.font.FontFamily
import de.rustymail.app.kern.MailFont

/** The family for mails that name none; set once for the app, read where a mail is drawn. */
val LocalMailFont = staticCompositionLocalOf { MailFont.SANS_SERIF }

/** The WebView's name for it: its standard font is exactly the font for content that names none. */
val MailFont.web: String
    get() =
        when (this) {
            MailFont.SANS_SERIF -> "sans-serif"
            MailFont.SERIF -> "serif"
        }

/** The plain view of a mail in [font]; sans-serif keeps the app's own type. */
fun Typography.forMail(font: MailFont): Typography =
    when (font) {
        MailFont.SANS_SERIF -> {
            this
        }

        MailFont.SERIF -> {
            val serif = FontFamily.Serif
            copy(
                bodyLarge = bodyLarge.copy(fontFamily = serif),
                bodyMedium = bodyMedium.copy(fontFamily = serif),
                titleLarge = titleLarge.copy(fontFamily = serif),
                titleMedium = titleMedium.copy(fontFamily = serif),
            )
        }
    }
