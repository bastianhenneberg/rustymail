package de.rustymail.app.lesen

import de.rustymail.app.kern.KernQuelle
import de.rustymail.kern.Anhanginhalt
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.runBlocking

/** Woher die Blätter eines Gesprächs ihre Bilder bekommen. */
interface Bilderquelle {
    /** Nachrichten, deren fremde Bilder die Person erlaubt hat. */
    val erlaubt: StateFlow<Set<String>>

    /** Die Bilder fremder Server in dieser einen Nachricht erlauben. */
    fun erlauben(nachrichtId: String)

    /** Für die WebView einer Nachricht, auf ihrem Lade-Thread. */
    fun anfrage(
        nachrichtId: String,
        adresse: String,
    ): Abschottung.Antwort
}

/** Die Bilder kommen über den Kern; die Zustimmung gilt, solange das Gespräch offen ist. */
class Mailbilder(
    private val quelle: KernQuelle,
) : Bilderquelle {
    private val erlaubtFluss = MutableStateFlow(emptySet<String>())
    override val erlaubt: StateFlow<Set<String>> = erlaubtFluss.asStateFlow()

    override fun erlauben(nachrichtId: String) = erlaubtFluss.update { it + nachrichtId }

    /**
     * Nie auf dem Hauptthread: blockiert, bis der Kern geantwortet hat. Ein
     * Fehler des Kerns heisst „gibt es nicht".
     */
    override fun anfrage(
        nachrichtId: String,
        adresse: String,
    ): Abschottung.Antwort =
        Abschottung.antworten(
            adresse,
            fremdeErlaubt = nachrichtId in erlaubtFluss.value,
            inline = { kennung -> holen { it.inlineBild(nachrichtId, kennung) } },
            fremd = { ziel -> holen { it.fremdesBild(ziel) } },
        )

    private fun holen(weg: suspend (KernInterface) -> Anhanginhalt) =
        runBlocking {
            try {
                weg(quelle.kern()).let { Abschottung.Bild(it.medientyp, it.inhalt) }
            } catch (_: Fehler) {
                null
            }
        }
}
