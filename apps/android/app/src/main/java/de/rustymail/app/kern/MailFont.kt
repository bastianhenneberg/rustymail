package de.rustymail.app.kern

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.io.File

/**
 * The font family for mails that name none, as on the desktop (#11585) — the
 * word is what the file holds, the same as the desktop's first line.
 */
enum class MailFont(
    val word: String,
) {
    SANS_SERIF("serifenlos"),
    SERIF("serif"),
}

/**
 * The chosen family, for this device only, like the desktop's. Without a file,
 * or with an unknown word: sans-serif, as Thunderbird shows them.
 */
class MailFontChoice(
    file: File,
) {
    private val store = Wortdatei(file)
    private val flow = MutableStateFlow(read())
    val font: StateFlow<MailFont> = flow.asStateFlow()

    fun set(font: MailFont) {
        flow.value = font
        store.schreiben(font.word)
    }

    private fun read(): MailFont {
        val word = store.lesen()
        return MailFont.entries.firstOrNull { it.word == word } ?: MailFont.SANS_SERIF
    }
}
