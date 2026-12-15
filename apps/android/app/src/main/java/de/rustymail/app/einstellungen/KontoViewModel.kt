package de.rustymail.app.einstellungen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.einrichten.Kontoformular
import de.rustymail.app.einrichten.aenderung
import de.rustymail.app.einrichten.formular
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.app.schreiben.editor.Schreibeditor
import de.rustymail.app.schreiben.editor.Schreibhilfe
import de.rustymail.kern.Anmeldeart
import de.rustymail.kern.Bild
import de.rustymail.kern.Datei
import de.rustymail.kern.Fehler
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
    /**
     * Die HTML-Signatur im Editor (#11455): bearbeitet wie eine Mail,
     * gespeichert als Schreibdokument. `null`, solange sie lädt.
     */
    val editor: Schreibeditor? = null,
    /** Neue Mails dieses Kontos beginnen formatiert (sonst als reiner Text). */
    val formatiert: Boolean = true,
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
    private val hilfe: Schreibhilfe = Schreibhilfe.Kern,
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
                val formatiert = quelle.kern().schreibweise(kontoId)
                zustandFluss.update {
                    it.copy(
                        signaturart = signatur.art,
                        editor = editorFuer(signatur),
                        htmlSignatur = signatur.takeIf { s -> s.html != null },
                        formatiert = formatiert,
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

    fun formatiertWaehlen(formatiert: Boolean) = zustandFluss.update { it.copy(formatiert = formatiert) }

    /** Die gespeicherte Signatur im Editor; ohne HTML ein leeres Dokument. */
    private fun editorFuer(signatur: Signatur): Schreibeditor {
        val html = signatur.html
        val dokument = if (html.isNullOrBlank()) hilfe.neuesDokument(null) else hilfe.ausHtml(html)
        val bilder = signatur.bilder.map { Bild(it.contentId, it.dateiname, it.medientyp, it.inhalt) }
        return Schreibeditor(dokument, bilder, verweisPruefen = hilfe::verweis)
    }

    /**
     * „HTML einfügen“ oder „Aus Datei laden“: Der Kern bereinigt, das
     * Ergebnis steht danach bearbeitbar im Editor (Rückgängig holt das
     * Vorige zurück). Gespeichert wird erst mit „Speichern“.
     */
    fun htmlImportieren(html: String) {
        val editor = zustandFluss.value.editor ?: return
        val einfuegung = hilfe.einfuegen(html)
        editor.laden(einfuegung.dokument, einfuegung.bilder)
        zustandFluss.update { it.copy(signaturart = Signaturart.HTML, hinweise = einfuegung.hinweise) }
    }

    fun bildEinfuegen(datei: Datei) {
        val editor = zustandFluss.value.editor ?: return
        try {
            editor.bildEinfuegen(hilfe.bildVorbereiten(datei))
        } catch (fehler: Fehler) {
            zustandFluss.update { it.copy(hinweise = listOf(fehler.alsMeldung())) }
        }
    }

    /**
     * Bilder einer gespeicherten Signatur, die noch von einem fremden
     * Server kommen, einmal holen und einbetten. Der Editor zeigt sie erst
     * danach — er lädt nichts aus dem Netz.
     */
    fun bilderUebernehmen() {
        if (zustandFluss.value.signaturLaeuft) return
        zustandFluss.update { it.copy(signaturLaeuft = true, meldung = null) }
        viewModelScope.launch {
            try {
                val signatur = quelle.kern().signaturBilderUebernehmen(kontoId)
                zustandFluss.update {
                    it.copy(
                        signaturLaeuft = false,
                        editor = editorFuer(signatur),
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
                val editor = stand.editor
                if (stand.signaturart == Signaturart.HTML && editor != null) {
                    val neue = editor.neueBilder()
                    kern.signaturDokumentSetzen(kontoId, editor.dokument(), neue)
                    editor.bilderAbgelegt(neue)
                } else {
                    kern.signaturArtSetzen(kontoId, Signaturart.TEXT)
                }
                kern.schreibweiseSetzen(kontoId, stand.formatiert)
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
