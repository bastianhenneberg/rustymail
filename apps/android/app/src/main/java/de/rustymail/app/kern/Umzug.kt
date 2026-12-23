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
): Quittung =
    // Count and what happened, as two entries: „1 Gespräch“ + „archiviert“, „1 conversation“ + „archived“.
    receipt(texts, verschiebung, "${anzahl(texts, verschiebung.threads.toInt())} $was")

/**
 * „1 Gespräch schlummert bis …“, „3 Gespräche schlummern bis …“: one entry,
 * because the verb follows the number.
 */
fun snoozeReceipt(
    texts: Texts,
    verschiebung: MoveReceipt,
    wann: String,
): Quittung {
    val count = verschiebung.threads.toInt()
    return receipt(texts, verschiebung, texts.plural(R.plurals.threads_snoozed_until, count, count, wann))
}

private fun receipt(
    texts: Texts,
    verschiebung: MoveReceipt,
    satz: String,
): Quittung {
    val ohne = verschiebung.withoutId.toInt()
    val receipt =
        when {
            verschiebung.messageIds.isEmpty() -> Quittung(texts.get(R.string.receipt_cannot_undo, satz), null)
            ohne > 0 -> Quittung(texts.plural(R.plurals.receipt_some_stay, ohne, satz, ohne), verschiebung)
            else -> Quittung(satz, verschiebung)
        }
    // Stopped halfway: undo is there for what moved, and the reason for the rest.
    val reason = verschiebung.failure ?: return receipt
    return receipt.copy(text = texts.get(R.string.receipt_stopped, receipt.text, reason))
}

fun anzahl(
    texts: Texts,
    gespraeche: Int,
): String = texts.plural(R.plurals.thread_count, gespraeche, gespraeche)
