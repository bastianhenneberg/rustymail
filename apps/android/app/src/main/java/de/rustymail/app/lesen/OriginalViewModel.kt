package de.rustymail.app.lesen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.kern.Anhanginhalt
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Koerper
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking

data class OriginalZustand(
    /** Das bereinigte HTML des Kerns, `null` solange es kommt. */
    val html: String? = null,
    /** Lädt die Mail Bilder von fremden Servern? Dann fragt die Ansicht. */
    val hatFremdes: Boolean = false,
    /** Die Person hat zugestimmt — nur für diese Ansicht. */
    val fremdeErlaubt: Boolean = false,
    val meldung: String? = null,
)

/**
 * Eine HTML-Mail im Original. Die WebView fragt jede Ressource hier an
 * ([anfrage]), auf ihrem eigenen Thread; geholt wird über den Kern.
 */
class OriginalViewModel(
    private val quelle: KernQuelle,
    private val ordnerId: String,
    private val threadId: String,
    private val nachrichtId: String,
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(OriginalZustand())
    val zustand: StateFlow<OriginalZustand> = zustandFluss.asStateFlow()

    init {
        viewModelScope.launch {
            try {
                val nachricht = quelle.kern().gespraech(ordnerId, threadId).firstOrNull { it.id == nachrichtId }
                val koerper = nachricht?.koerper
                if (koerper is Koerper.Html) {
                    zustandFluss.update {
                        it.copy(html = koerper.html, hatFremdes = Abschottung.hatFremdes(koerper.html))
                    }
                } else {
                    zustandFluss.update { it.copy(meldung = "Diese Nachricht hat kein HTML.") }
                }
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(meldung = fehler.alsMeldung()) }
            }
        }
    }

    fun fremdeLaden() = zustandFluss.update { it.copy(fremdeErlaubt = true) }

    fun meldungGezeigt() = zustandFluss.update { it.copy(meldung = null) }

    /**
     * Für die WebView, auf ihrem Lade-Thread (nie dem Hauptthread): blockiert,
     * bis der Kern geantwortet hat. Ein Fehler des Kerns heisst „gibt es nicht".
     */
    fun anfrage(adresse: String): Abschottung.Antwort =
        Abschottung.antworten(
            adresse,
            fremdeErlaubt = zustandFluss.value.fremdeErlaubt,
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
