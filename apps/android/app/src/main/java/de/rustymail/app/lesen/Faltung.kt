package de.rustymail.app.lesen

import de.rustymail.kern.Dokument
import de.rustymail.kern.Koerper
import de.rustymail.kern.NachrichtAnsicht
import de.rustymail.kern.dokumentAusHtml
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Die gekürzten Fassungen einer Nachricht. Was wegfallen darf, entscheidet
 * der Kern (`faden.rs`): nur, was nachweislich schon im Gespräch steht.
 */
data class Fassungen(
    val ohneVerlauf: Koerper?,
    val ohneSignatur: Koerper?,
)

/** Macht aus den Faltungen des Kerns Körper, je Nachricht. */
fun interface Falter {
    suspend fun falten(nachrichten: List<NachrichtAnsicht>): Map<String, Fassungen>
}

/** Zerlegt gefaltetes HTML im Kern. Das rechnet, deshalb nicht auf dem Hauptthread. */
class KernFalter(
    private val rechnen: CoroutineDispatcher = Dispatchers.Default,
) : Falter {
    override suspend fun falten(nachrichten: List<NachrichtAnsicht>) =
        withContext(rechnen) { fassungen(nachrichten, ::dokumentAusHtml) }
}

internal fun fassungen(
    nachrichten: List<NachrichtAnsicht>,
    zerlegen: (String) -> Dokument,
): Map<String, Fassungen> =
    nachrichten
        .mapNotNull { nachricht ->
            val faltung = nachricht.faltung ?: return@mapNotNull null
            if (faltung.ohneVerlauf == null && faltung.ohneSignatur == null) return@mapNotNull null
            val gekuerzt = { inhalt: String -> nachricht.koerper.mit(inhalt, zerlegen) }
            nachricht.id to Fassungen(faltung.ohneVerlauf?.let(gekuerzt), faltung.ohneSignatur?.let(gekuerzt))
        }.toMap()

private fun Koerper.mit(
    inhalt: String,
    zerlegen: (String) -> Dokument,
): Koerper =
    when (this) {
        is Koerper.Text -> Koerper.Text(inhalt)
        is Koerper.Html -> copy(dokument = zerlegen(inhalt), html = inhalt)
    }

/**
 * Was von einer Nachricht zu sehen ist: ohne belegten Verlauf, ohne
 * wiederholte Signatur — je nachdem, was aufgeklappt ist.
 */
internal fun sichtbar(
    nachricht: NachrichtAnsicht,
    zustand: GespraechZustand,
): Koerper {
    val fassungen = zustand.fassungen[nachricht.id]
    if (fassungen == null || nachricht.id in zustand.stapel.verlaufOffen) return nachricht.koerper
    return fassungen.ohneSignatur?.takeIf { nachricht.id !in zustand.stapel.signaturOffen }
        ?: fassungen.ohneVerlauf
        ?: nachricht.koerper
}
