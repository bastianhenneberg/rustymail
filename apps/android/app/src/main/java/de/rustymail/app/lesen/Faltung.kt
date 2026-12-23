package de.rustymail.app.lesen

import de.rustymail.core.Body
import de.rustymail.core.MailDocument
import de.rustymail.core.MessageInfo
import de.rustymail.core.documentFromHtml
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Die gekürzten Fassungen einer Nachricht. Was wegfallen darf, entscheidet
 * der Kern (`faden.rs`): nur, was nachweislich schon im Gespräch steht.
 */
data class Fassungen(
    val ohneVerlauf: Body?,
    val ohneSignatur: Body?,
)

/** Macht aus den Faltungen des Kerns Körper, je Nachricht. */
fun interface Falter {
    suspend fun falten(nachrichten: List<MessageInfo>): Map<String, Fassungen>
}

/** Zerlegt gefaltetes HTML im Kern. Das rechnet, deshalb nicht auf dem Hauptthread. */
class KernFalter(
    private val rechnen: CoroutineDispatcher = Dispatchers.Default,
) : Falter {
    override suspend fun falten(nachrichten: List<MessageInfo>) =
        withContext(rechnen) { fassungen(nachrichten, ::documentFromHtml) }
}

internal fun fassungen(
    nachrichten: List<MessageInfo>,
    zerlegen: (String) -> MailDocument,
): Map<String, Fassungen> =
    nachrichten
        .mapNotNull { nachricht ->
            val faltung = nachricht.quoteFold ?: return@mapNotNull null
            if (faltung.withoutQuote == null && faltung.withoutSignature == null) return@mapNotNull null
            val gekuerzt = { inhalt: String -> nachricht.body.mit(inhalt, zerlegen) }
            nachricht.id to Fassungen(faltung.withoutQuote?.let(gekuerzt), faltung.withoutSignature?.let(gekuerzt))
        }.toMap()

private fun Body.mit(
    inhalt: String,
    zerlegen: (String) -> MailDocument,
): Body =
    when (this) {
        is Body.Text -> Body.Text(inhalt)
        is Body.Html -> copy(document = zerlegen(inhalt), html = inhalt)
    }

/**
 * Was von einer Nachricht zu sehen ist: ohne belegten Verlauf, ohne
 * wiederholte Signatur — je nachdem, was aufgeklappt ist.
 */
internal fun sichtbar(
    nachricht: MessageInfo,
    zustand: GespraechZustand,
): Body {
    val fassungen = zustand.fassungen[nachricht.id]
    if (fassungen == null || nachricht.id in zustand.stapel.verlaufOffen) return nachricht.body
    return fassungen.ohneSignatur?.takeIf { nachricht.id !in zustand.stapel.signaturOffen }
        ?: fassungen.ohneVerlauf
        ?: nachricht.body
}
