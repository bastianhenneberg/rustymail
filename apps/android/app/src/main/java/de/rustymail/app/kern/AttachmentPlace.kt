package de.rustymail.app.kern

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.io.File

/** Where an open mail lists its attachments, as on iOS (#12060) — the word is what the file holds. */
enum class AttachmentPlace(
    val word: String,
) {
    ABOVE("above"),
    BELOW("below"),
}

/** The chosen place, for this device only. Without a file, or with an unknown word: above the mail. */
class AttachmentPlaceChoice(
    file: File,
) {
    private val store = Wortdatei(file)
    private val flow = MutableStateFlow(read())
    val place: StateFlow<AttachmentPlace> = flow.asStateFlow()

    fun set(place: AttachmentPlace) {
        flow.value = place
        store.schreiben(place.word)
    }

    private fun read(): AttachmentPlace {
        val word = store.lesen()
        return AttachmentPlace.entries.firstOrNull { it.word == word } ?: AttachmentPlace.ABOVE
    }
}
