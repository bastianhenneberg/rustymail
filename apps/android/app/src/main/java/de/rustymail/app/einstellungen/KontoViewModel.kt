package de.rustymail.app.einstellungen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.einrichten.Kontoformular
import de.rustymail.app.einrichten.aenderung
import de.rustymail.app.einrichten.formular
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.kern.Anmeldeart
import de.rustymail.kern.Fehler
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class KontoZustand(
    /** `null`, solange die Einstellungen kommen. */
    val formular: Kontoformular? = null,
    val beschriftung: String = "",
    val signatur: String = "",
    /** Browser-Anmeldung: Server und Passwort sind dann nicht zu ändern. */
    val browseranmeldung: Boolean = false,
    val laeuft: Boolean = false,
    val meldung: String? = null,
    /** Gespeichert oder entfernt: Die Oberfläche geht zurück. */
    val fertig: Fertig? = null,
)

enum class Fertig { GESPEICHERT, ENTFERNT }

/**
 * Ein Konto bearbeiten: Name, Server, Passwort (leer: bleibt), Signatur —
 * oder es entfernen. Ein anderer Server leert im Kern den Bestand des Kontos.
 */
class KontoViewModel(
    private val quelle: KernQuelle,
    private val kontoId: String,
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(KontoZustand())
    val zustand: StateFlow<KontoZustand> = zustandFluss.asStateFlow()
    private var anmeldeart = Anmeldeart.PASSWORT

    init {
        viewModelScope.launch {
            try {
                val einstellungen = quelle.kern().kontoEinstellungen(kontoId)
                anmeldeart = einstellungen.verbindung.anmeldeart
                zustandFluss.update {
                    it.copy(
                        formular = formular(einstellungen),
                        beschriftung = einstellungen.beschriftung,
                        signatur = einstellungen.signatur.orEmpty(),
                        browseranmeldung = einstellungen.verbindung.anbieter != null,
                    )
                }
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(meldung = fehler.alsMeldung()) }
            }
        }
    }

    fun aendern(aenderung: (Kontoformular) -> Kontoformular) =
        zustandFluss.update { stand -> stand.copy(formular = stand.formular?.let(aenderung), meldung = null) }

    fun beschriftungAendern(text: String) = zustandFluss.update { it.copy(beschriftung = text) }

    fun signaturAendern(text: String) = zustandFluss.update { it.copy(signatur = text) }

    fun speichern() {
        val stand = zustandFluss.value
        val formular = stand.formular?.takeUnless { stand.laeuft } ?: return
        val aenderung =
            try {
                aenderung(formular, stand.beschriftung, anmeldeart)
            } catch (fehler: Fehler.Eingabe) {
                zustandFluss.update { it.copy(meldung = fehler.grund) }
                return
            }
        zustandFluss.update { it.copy(laeuft = true) }
        viewModelScope.launch {
            try {
                val kern = quelle.kern()
                kern.kontoBearbeiten(kontoId, aenderung)
                kern.signaturSetzen(kontoId, stand.signatur.ifBlank { null })
                zustandFluss.update { it.copy(laeuft = false, fertig = Fertig.GESPEICHERT) }
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(laeuft = false, meldung = fehler.alsMeldung()) }
            }
        }
    }

    fun entfernen() {
        zustandFluss.update { it.copy(laeuft = true) }
        viewModelScope.launch {
            try {
                quelle.kern().kontoEntfernen(kontoId)
                zustandFluss.update { it.copy(laeuft = false, fertig = Fertig.ENTFERNT) }
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(laeuft = false, meldung = fehler.alsMeldung()) }
            }
        }
    }
}
