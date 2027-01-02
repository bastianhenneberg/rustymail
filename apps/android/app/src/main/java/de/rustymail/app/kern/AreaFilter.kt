package de.rustymail.app.kern

import de.rustymail.core.AccountArea
import de.rustymail.core.AccountInfo
import java.io.File

/** Whose accounts the mailbox shows, as on the desktop (#12120); the word is what the file holds. */
enum class AreaFilter(
    val word: String,
) {
    ALL("all"),
    PRIVATE("private"),
    BUSINESS("business"),
    ;

    fun shows(account: AccountInfo) =
        when (this) {
            ALL -> true
            PRIVATE -> account.area == AccountArea.PRIVATE
            BUSINESS -> account.area == AccountArea.BUSINESS
        }
}

/**
 * The chosen area, for this device only. It decides what is shown and nothing
 * else: new mail notifies from every account. Without a file, or with an
 * unknown word, everything is shown: nothing may vanish by itself.
 */
class AreaFilterChoice(
    file: File,
) {
    private val store = Wortdatei(file)
    var filter: AreaFilter = read()
        private set

    fun set(filter: AreaFilter) {
        this.filter = filter
        store.schreiben(filter.word)
    }

    private fun read(): AreaFilter {
        val word = store.lesen()
        return AreaFilter.entries.firstOrNull { it.word == word } ?: AreaFilter.ALL
    }
}
