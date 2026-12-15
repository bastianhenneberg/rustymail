package de.rustymail.app.kern

import de.rustymail.kern.KernInterface
import de.rustymail.kern.Ordnerrolle
import de.rustymail.kern.Verschiebung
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
    val verschiebung: Verschiebung?,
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
    val rolle: Ordnerrolle,
    val verb: String,
) {
    ARCHIV(Ordnerrolle.ARCHIV, "archiviert"),
    PAPIERKORB(Ordnerrolle.PAPIERKORB, "gelöscht"),
}

/**
 * Bringt Gespräche aus [ordnerId] ins Archiv oder in den Papierkorb — mit
 * Quittung, also zurücknehmbar. Den Zielordner sucht der Kern, auch auf
 * Servern, die seine Rolle nicht nennen.
 */
suspend fun KernInterface.umziehen(
    ordnerId: String,
    threadIds: List<String>,
    ziel: Ziel,
): Quittung = quittung(gespraecheWegraeumen(ordnerId, threadIds, ziel.rolle), ziel.verb)

/** „1 Gespräch archiviert", „3 Gespräche verschoben nach Rechnungen". */
fun quittung(
    verschiebung: Verschiebung,
    was: String,
): Quittung {
    val satz = "${anzahl(verschiebung.gespraeche.toInt())} $was"
    val ohne = verschiebung.ohneKennung.toInt()
    return when {
        verschiebung.messageIds.isEmpty() -> Quittung("$satz — nicht zurücknehmbar (ohne Message-ID)", null)
        ohne > 0 -> Quittung("$satz — $ohne davon ohne Message-ID, die bleiben", verschiebung)
        else -> Quittung(satz, verschiebung)
    }
}

fun anzahl(gespraeche: Int): String = if (gespraeche == 1) "1 Gespräch" else "$gespraeche Gespräche"
