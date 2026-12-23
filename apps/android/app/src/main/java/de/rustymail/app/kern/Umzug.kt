package de.rustymail.app.kern

import androidx.annotation.StringRes
import de.rustymail.app.R
import de.rustymail.app.ui.Texts
import de.rustymail.core.CoreInterface
import de.rustymail.core.FolderRole
import de.rustymail.core.MoveReceipt
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow

/**
 * Ein Umzug, den die Person zurücknehmen kann: was die Leiste sagt, und die
 * Quittung des Kerns für `verschiebenRueckgaengig`. Ohne Quittung (nichts
 * mit Message-ID dabei) gibt es kein Rückgängig, nur den Satz.
 */
data class Quittung(
    val text: String,
    val verschiebung: MoveReceipt?,
)

/**
 * Quittungen von Bildschirmen, die danach zugehen: Ein Gespräch, das
 * archiviert wird, schliesst sich — das Rückgängig zeigt das Postfach.
 */
class Quittungen {
    private val fluss = MutableSharedFlow<Quittung>(extraBufferCapacity = 4)
    val alle: SharedFlow<Quittung> = fluss.asSharedFlow()

    fun melden(quittung: Quittung) {
        fluss.tryEmit(quittung)
    }
}

/** Wohin Archivieren und Löschen gehen. */
enum class Ziel(
    val rolle: FolderRole,
    @StringRes val verb: Int,
) {
    ARCHIV(FolderRole.ARCHIVE, R.string.archived),
    PAPIERKORB(FolderRole.TRASH, R.string.deleted),
}

/**
 * Bringt Gespräche aus [ordnerId] ins Archiv oder in den Papierkorb — mit
 * Quittung, also zurücknehmbar. Den Zielordner sucht der Kern, auch auf
 * Servern, die seine Rolle nicht nennen.
 */
suspend fun CoreInterface.umziehen(
    texts: Texts,
    ordnerId: String,
    threadIds: List<String>,
    ziel: Ziel,
): Quittung = quittung(texts, putThreadsAway(ordnerId, threadIds, ziel.rolle), texts.get(ziel.verb))

/** „1 Gespräch archiviert", „3 Gespräche verschoben nach Rechnungen". */
fun quittung(
    texts: Texts,
    verschiebung: MoveReceipt,
    was: String,
): Quittung {
    // Count and what happened, as two entries: „1 Gespräch“ + „archiviert“, „1 conversation“ + „archived“.
    val satz = "${anzahl(texts, verschiebung.threads.toInt())} $was"
    val ohne = verschiebung.withoutId.toInt()
    return when {
        verschiebung.messageIds.isEmpty() -> Quittung(texts.get(R.string.receipt_cannot_undo, satz), null)
        ohne > 0 -> Quittung(texts.plural(R.plurals.receipt_some_without_id, ohne, satz, ohne), verschiebung)
        else -> Quittung(satz, verschiebung)
    }
}

fun anzahl(
    texts: Texts,
    gespraeche: Int,
): String = texts.plural(R.plurals.thread_count, gespraeche, gespraeche)
