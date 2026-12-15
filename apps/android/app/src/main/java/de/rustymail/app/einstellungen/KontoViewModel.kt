package de.rustymail.app.einstellungen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.einrichten.Kontoformular
import de.rustymail.app.einrichten.aenderung
import de.rustymail.app.einrichten.formular
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.kern.Anmeldeart
import de.rustymail.kern.Datei
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Signatur
import de.rustymail.kern.Signaturart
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
    /** Text oder HTML (#11448). Gilt erst mit „Speichern“. */
    val signaturart: Signaturart = Signaturart.TEXT,
    /** Der HTML-Quelltext im Feld — nach „Übernehmen“ die bereinigte Fassung. */
    val html: String = "",
    /** Die gespeicherte HTML-Signatur, für Vorschau und „Bilder übernehmen“. */
    val htmlSignatur: Signatur? = null,
    /** Was beim letzten Übernehmen entfernt oder abgelehnt wurde. */
    val hinweise: List<String> = emptyList(),
    val signaturLaeuft: Boolean = false,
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
                val signatur = quelle.kern().signatur(kontoId)
                zustandFluss.update {
                    it.copy(
                        signaturart = signatur.art,
                        html = signatur.html.orEmpty(),
                        htmlSignatur = signatur.takeIf { s -> s.html != null },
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

    fun signaturartWaehlen(art: Signaturart) = zustandFluss.update { it.copy(signaturart = art) }

    fun htmlAendern(text: String) = zustandFluss.update { it.copy(html = text) }

    /** Das HTML aus dem Feld bereinigen, Bilder einbetten, speichern. */
    fun htmlUebernehmen() = signaturArbeit { kern, html -> kern.htmlSignaturSetzen(kontoId, html) }

    /** Erst übernehmen (sonst ginge, was im Feld steht, verloren), dann das Bild anhängen. */
    fun bildEinfuegen(datei: Datei) =
        signaturArbeit { kern, html ->
            val hinweise = kern.htmlSignaturSetzen(kontoId, html).hinweise
            kern.signaturBildEinfuegen(kontoId, datei).let { it.copy(hinweise = hinweise + it.hinweise) }
        }

    fun bilderUebernehmen() =
        signaturArbeit { kern, html ->
            val hinweise = kern.htmlSignaturSetzen(kontoId, html).hinweise
            kern.signaturBilderUebernehmen(kontoId).let { it.copy(hinweise = hinweise + it.hinweise) }
        }

    private fun signaturArbeit(arbeit: suspend (KernInterface, String) -> Signatur) {
        val stand = zustandFluss.value
        if (stand.signaturLaeuft) return
        zustandFluss.update { it.copy(signaturLaeuft = true, signaturart = Signaturart.HTML, meldung = null) }
        viewModelScope.launch {
            try {
                val signatur = arbeit(quelle.kern(), stand.html)
                zustandFluss.update {
                    it.copy(
                        signaturLaeuft = false,
                        html = signatur.html.orEmpty(),
                        htmlSignatur = signatur.takeIf { s -> s.html != null },
                        hinweise = signatur.hinweise,
                    )
                }
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(signaturLaeuft = false, hinweise = listOf(fehler.alsMeldung())) }
            }
        }
    }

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
                // Die Klartext-Signatur bleibt in jedem Fall stehen; welche gilt, sagt die Art.
                when (stand.signaturart) {
                    Signaturart.HTML -> kern.htmlSignaturSetzen(kontoId, stand.html)
                    Signaturart.TEXT -> kern.signaturArtSetzen(kontoId, Signaturart.TEXT)
                }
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
