package de.rustymail.app.kern

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.io.File

/** In which order a conversation stands, as on the desktop (#11775) — the word is what the file holds. */
enum class ReadingOrder(
    val word: String,
) {
    OLDEST_FIRST("oldest_first"),
    NEWEST_FIRST("newest_first"),
}

/**
 * The chosen order, for this device only: a phone held in one hand may want
 * the newest on top while the desktop reads top-down. Without a file, or with
 * an unknown word: oldest first.
 */
class ReadingOrderChoice(
    file: File,
) {
    private val store = Wortdatei(file)
    private val flow = MutableStateFlow(read())
    val order: StateFlow<ReadingOrder> = flow.asStateFlow()

    fun set(order: ReadingOrder) {
        flow.value = order
        store.schreiben(order.word)
    }

    private fun read(): ReadingOrder {
        val word = store.lesen()
        return ReadingOrder.entries.firstOrNull { it.word == word } ?: ReadingOrder.OLDEST_FIRST
    }
}
