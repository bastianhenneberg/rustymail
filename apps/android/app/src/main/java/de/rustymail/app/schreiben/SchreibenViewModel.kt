package de.rustymail.app.schreiben

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.alsMeldung
import de.rustymail.app.navigation.Schreibauftrag
import de.rustymail.app.schreiben.editor.Schreibeditor
import de.rustymail.app.schreiben.editor.Schreibhilfe
import de.rustymail.kern.AnhangAnsicht
import de.rustymail.kern.Bild
import de.rustymail.kern.Datei
import de.rustymail.kern.Entwurfsinhalt
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import de.rustymail.kern.Schreibart
import de.rustymail.kern.Schreibdokument
import de.rustymail.kern.Signatur
import de.rustymail.kern.Signaturart
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

data class SchreibenZustand(
    /** `null`, solange Vorlage oder Entwurf noch kommen. */
    val inhalt: Entwurfsinhalt? = null,
    val laeuft: Boolean = false,
    val meldung: String? = null,
    /** Ein früherer Versand brach ab; die Person entscheidet (Zeitpunkt in ms). */
    val versandUnklarSeit: Long? = null,
    /** Gesendet oder verworfen: Die Oberfläche geht zurück. */
    val fertig: Boolean = false,
    /** Nach dem Senden: was die Oberfläche kurz sagt. */
    val ergebnis: String? = null,
    /** Ein gespeicherter Entwurf, der weitergeschrieben wird. */
    val fortgesetzt: Boolean = false,
    /**
     * Die HTML-Signatur des Kontos, für die Vorschau unter dem Text. Ob sie
     * mitgeht, sagt [Entwurfsinhalt.mitSignatur]. Eine Klartext-Signatur
     * steht im Text und braucht das nicht.
     */
    val signatur: Signatur? = null,
    /**
     * Formatiert geschrieben: der Editor. `null` heisst „Nur Text“ — dann
     * gilt [Entwurfsinhalt.text] aus dem einfachen Textfeld.
     */
    val editor: Schreibeditor? = null,
    /** Beim Wechsel zu „Nur Text“ ginge Formatierung verloren: erst fragen. */
    val nurTextFragen: Boolean = false,
    /** What goes with the mail, as the core holds it for the draft. */
    val attachments: List<AnhangAnsicht> = emptyList(),
)

/**
 * Schreiben, Antworten, Weiterleiten — immer über einen Entwurf: Er wird
 * nach jeder Pause im Tippen auf dem Gerät gesichert, und gesendet wird der
 * gesicherte Stand. Stirbt die App dabei, ist die Mail noch da.
 *
 * [nachher] überlebt den Bildschirm: Dort läuft das letzte Sichern, wenn die
 * Person die Maske verlässt.
 *
 * Viele Funktionen, weil jede eine Handlung der Maske ist (Kopffelder,
 * Senden, Entwurf, Formatierung); die Oberfläche ruft sie über [SchreibenAktionen].
 */
@Suppress("TooManyFunctions")
class SchreibenViewModel(
    private val quelle: KernQuelle,
    auftrag: Schreibauftrag,
    private val nachher: CoroutineScope,
    private val hilfe: Schreibhilfe = Schreibhilfe.Kern,
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(SchreibenZustand())
    val zustand: StateFlow<SchreibenZustand> = zustandFluss.asStateFlow()

    private var entwurfId: String? = null
    private var stand = 0L
    private var gesichert: Entwurfsinhalt? = null
    private var sichernPlan: Job? = null
    private val sichernSperre = Mutex()

    init {
        viewModelScope.launch {
            try {
                val kern = quelle.kern()
                when (auftrag) {
                    is Schreibauftrag.Vorlage -> {
                        val vorlage = kern.schreibvorlage(auftrag.kontoId, auftrag.art, auftrag.bezugNachrichtId)
                        entwurfId = vorlage.entwurfId
                        val zitat = vorlage.zitat?.let { zitatEinleiten(vorlage.art, it) }
                        // Formatiert: das Original als Dokument, beim Antworten eine Zitatebene tiefer.
                        val dokument =
                            if (!vorlage.formatiert) {
                                null
                            } else {
                                vorlage.zitat?.let {
                                    hilfe.zitatDokument(
                                        antwort = vorlage.art != Schreibart.WEITERLEITEN,
                                        signatur = vorlage.signatur,
                                        einleitung = zitatKopf(vorlage.art, it),
                                        original = it.dokument,
                                    )
                                } ?: hilfe.neuesDokument(vorlage.signatur)
                            }
                        zustandFluss.update {
                            it.copy(
                                inhalt =
                                    Entwurfsinhalt(
                                        kontoId = vorlage.kontoId,
                                        art = vorlage.art,
                                        bezugNachrichtId = vorlage.bezugNachrichtId,
                                        an = adressfeld(vorlage.an),
                                        kopie = adressfeld(vorlage.kopie),
                                        blindkopie = "",
                                        betreff = vorlage.betreff,
                                        text = vorbelegung(vorlage.signatur, zitat),
                                        mitSignatur = vorlage.htmlSignatur,
                                        dokument = null,
                                    ),
                                editor = dokument?.let { d -> neuerEditor(d, emptyList()) },
                            )
                        }
                        if (vorlage.htmlSignatur) signaturLaden(kern, vorlage.kontoId)
                    }

                    is Schreibauftrag.Entwurf -> {
                        val entwurf = kern.entwurfOeffnen(auftrag.ordnerId, auftrag.schluessel)
                        entwurfId = entwurf.id
                        stand = entwurf.stand
                        gesichert = entwurf.inhalt
                        zustandFluss.update {
                            it.copy(
                                inhalt = entwurf.inhalt.copy(dokument = null),
                                versandUnklarSeit = entwurf.versandUnklarSeit,
                                fortgesetzt = true,
                                attachments = entwurf.anhaenge,
                                editor = entwurf.inhalt.dokument?.let { d -> neuerEditor(d, entwurf.bilder) },
                            )
                        }
                        signaturLaden(kern, entwurf.inhalt.kontoId)
                    }
                }
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(meldung = fehler.alsMeldung()) }
            }
        }
    }

    /** Ohne Signatur bleibt die Maske benutzbar: Die Vorschau fehlt dann, mehr nicht. */
    private suspend fun signaturLaden(
        kern: KernInterface,
        kontoId: String,
    ) {
        val signatur =
            try {
                kern.signatur(kontoId)
            } catch (_: Fehler) {
                return
            }
        if (signatur.art == Signaturart.HTML && signatur.html != null) {
            zustandFluss.update { it.copy(signatur = signatur) }
        }
    }

    private fun neuerEditor(
        dokument: Schreibdokument,
        bilder: List<Bild>,
    ) = Schreibeditor(dokument, bilder, beiAenderung = ::spaeterSichern, verweisPruefen = hilfe::verweis)

    /** Kopffelder und, bei „Nur Text“, der Text. Der formatierte Text steht im Editor. */
    fun aendern(aenderung: (Entwurfsinhalt) -> Entwurfsinhalt) {
        val inhalt = zustandFluss.value.inhalt ?: return
        zustandFluss.update { it.copy(inhalt = aenderung(inhalt), meldung = null) }
        spaeterSichern()
    }

    /**
     * „Formatiert“ oder „Nur Text“ für diese Mail. Nach „Nur Text“ geht
     * die Formatierung verloren; steht welche da, wird erst gefragt
     * ([SchreibenZustand.nurTextFragen], Antwort in [nurTextAntworten]).
     */
    fun schreibweiseWaehlen(formatiert: Boolean) {
        val jetzt = zustandFluss.value
        val inhalt = jetzt.inhalt ?: return
        val editor = jetzt.editor
        when {
            formatiert && editor == null -> {
                zustandFluss.update { it.copy(editor = neuerEditor(hilfe.ausText(inhalt.text), emptyList())) }
                spaeterSichern()
            }

            !formatiert && editor != null -> {
                val dokument = editor.dokument()
                if (hilfe.ausText(hilfe.alsText(dokument)) == dokument) {
                    nurTextWerden(editor)
                } else {
                    zustandFluss.update { it.copy(nurTextFragen = true) }
                }
            }
        }
    }

    /** Gefragt, ob die Formatierung gehen darf: ja oder nein. */
    fun nurTextAntworten(bestaetigt: Boolean) {
        zustandFluss.update { it.copy(nurTextFragen = false) }
        val editor = zustandFluss.value.editor
        if (bestaetigt && editor != null) nurTextWerden(editor)
    }

    private fun nurTextWerden(editor: Schreibeditor) {
        val text = hilfe.alsText(editor.dokument())
        zustandFluss.update { it.copy(inhalt = it.inhalt?.copy(text = text), editor = null) }
        spaeterSichern()
    }

    /** HTML aus der Zwischenablage, bereinigt vom Kern. Was er entfernt hat, sagt er. */
    fun htmlEinfuegen(html: String) {
        val editor = zustandFluss.value.editor ?: return
        val einfuegung = hilfe.einfuegen(html)
        editor.einfuegen(einfuegung.dokument, einfuegung.bilder)
        einfuegung.hinweise.firstOrNull()?.let { hinweis -> zustandFluss.update { it.copy(meldung = hinweis) } }
    }

    fun bildEinfuegen(datei: Datei) {
        val editor = zustandFluss.value.editor ?: return
        try {
            editor.bildEinfuegen(hilfe.bildVorbereiten(datei))
        } catch (fehler: Fehler) {
            zustandFluss.update { it.copy(meldung = fehler.alsMeldung()) }
        }
    }

    private fun spaeterSichern() {
        sichernPlan?.cancel()
        sichernPlan =
            viewModelScope.launch {
                delay(PAUSE_MS)
                sichernOderMelden()
            }
    }

    fun senden() {
        val jetzt = zustandFluss.value
        val inhalt = jetzt.inhalt?.takeUnless { jetzt.laeuft }?.let(::vollstaendig) ?: return
        // Eine Weiterleitung trägt die alte Nachricht und darf ohne eigenen Text gehen.
        if (inhalt.art != Schreibart.WEITERLEITEN && ohneEigenenText(inhalt.art, inhalt.text)) {
            zustandFluss.update { it.copy(meldung = "Die Nachricht ist leer.") }
            return
        }
        sichernPlan?.cancel()
        zustandFluss.update { it.copy(laeuft = true, meldung = null) }
        viewModelScope.launch {
            try {
                // Gesendet wird, was gesichert ist — also erst sichern.
                sichern(auchLeer = true)
                quelle.kern().entwurfSenden(entwurfId ?: return@launch)
                zustandFluss.update { it.copy(laeuft = false, fertig = true, ergebnis = "Gesendet.") }
            } catch (fehler: Fehler.VersandUnklar) {
                zustandFluss.update { it.copy(laeuft = false, versandUnklarSeit = fehler.seit) }
            } catch (fehler: Fehler) {
                // Die Maske bleibt offen: Wer sie bei einer Ablehnung schliesst,
                // verliert den Text.
                zustandFluss.update { it.copy(laeuft = false, meldung = fehler.alsMeldung()) }
            }
        }
    }

    /** Die Antwort auf „Ob die Mail rausging, ist unklar". */
    fun versandKlaeren(gesendet: Boolean) {
        val id = entwurfId ?: return
        zustandFluss.update { it.copy(versandUnklarSeit = null) }
        viewModelScope.launch {
            try {
                quelle.kern().entwurfVersandKlaeren(id, gesendet)
                if (gesendet) {
                    zustandFluss.update { it.copy(fertig = true, ergebnis = "Als gesendet behandelt.") }
                } else {
                    senden()
                }
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(meldung = fehler.alsMeldung()) }
            }
        }
    }

    fun verwerfen() {
        sichernPlan?.cancel()
        val id = entwurfId
        viewModelScope.launch {
            try {
                // Einen Entwurf, den es noch nicht gibt, gibt es auch nicht zu verwerfen.
                if (id != null && gesichert != null) {
                    quelle.kern().entwurfVerwerfen(id)
                    val kontoId = zustandFluss.value.inhalt?.kontoId
                    if (kontoId != null) zumServer(kontoId)
                }
                zustandFluss.update { it.copy(fertig = true, ergebnis = "Verworfen.") }
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(meldung = fehler.alsMeldung()) }
            }
        }
    }

    /**
     * Nimmt die Serverkopie eines verworfenen Entwurfs gleich weg, wie der
     * Desktop — sonst läge sie bis zum nächsten Abgleich noch in „Entwürfe“.
     */
    private fun zumServer(kontoId: String) {
        nachher.launch {
            try {
                quelle.kern().entwuerfeAbgleichen(kontoId)
            } catch (_: Fehler) {
                // Ohne Netz: Der nächste Abgleich nimmt es mit.
            }
        }
    }

    fun meldungGezeigt() = zustandFluss.update { it.copy(meldung = null) }

    /**
     * Files from the picker go with the mail. The core attaches only to a
     * saved draft, so the draft is saved first; over its limit (25 MB
     * together) nothing is attached and its sentence says why.
     */
    fun attach(dateien: List<Datei>) {
        if (dateien.isEmpty()) return
        attachmentCall { kern, id ->
            sichern(auchLeer = true)
            kern.entwurfAnhaengen(id, dateien)
        }
    }

    fun removeAttachment(anhangId: String) = attachmentCall { kern, id -> kern.entwurfAnhangEntfernen(id, anhangId) }

    private fun attachmentCall(call: suspend (KernInterface, String) -> List<AnhangAnsicht>) {
        val id = entwurfId ?: return
        viewModelScope.launch {
            try {
                val attachments = call(quelle.kern(), id)
                zustandFluss.update { it.copy(attachments = attachments) }
            } catch (fehler: Fehler) {
                zustandFluss.update { it.copy(meldung = fehler.alsMeldung()) }
            }
        }
    }

    /** Die Maske geht zu, ohne Senden oder Verwerfen: das Letzte noch sichern. */
    override fun onCleared() {
        if (!zustandFluss.value.fertig) nachher.launch { sichernOderMelden() }
    }

    private suspend fun sichernOderMelden() {
        try {
            sichern()
        } catch (fehler: Fehler) {
            zustandFluss.update { it.copy(meldung = "Nicht gesichert: ${fehler.alsMeldung()}") }
        }
    }

    /**
     * Sichert den Stand, wenn er sich geändert hat. Eine Maske, in der noch
     * niemand etwas geschrieben hat, ist kein Entwurf — ausser vor dem Senden.
     */
    private suspend fun sichern(auchLeer: Boolean = false) {
        sichernSperre.withLock {
            val inhalt = zustandFluss.value.inhalt?.let(::vollstaendig)
            val id = entwurfId
            if (inhalt == null || id == null || !lohnt(inhalt, auchLeer)) return
            stand += 1
            val kern = quelle.kern()
            val attachments = kern.entwurfSpeichern(id, stand, inhalt)
            gesichert = inhalt
            // A forward brings the original's attachments with its first save.
            zustandFluss.update { it.copy(attachments = attachments) }
            // Wie auf dem Desktop: Die Bilder gehen nach dem Speichern zum
            // Entwurf, den es erst dann sicher gibt; gesendet wird danach.
            val editor = zustandFluss.value.editor
            val neue = editor?.neueBilder().orEmpty()
            if (neue.isNotEmpty()) {
                kern.entwurfBilderAblegen(id, neue)
                editor?.bilderAbgelegt(neue)
            }
        }
    }

    /** Der Inhalt samt Text und Dokument aus dem Editor — so, wie er gespeichert wird. */
    private fun vollstaendig(inhalt: Entwurfsinhalt): Entwurfsinhalt {
        val editor = zustandFluss.value.editor ?: return inhalt.copy(dokument = null)
        val dokument = editor.dokument()
        return inhalt.copy(text = hilfe.alsText(dokument), dokument = dokument)
    }

    /**
     * Ob [inhalt] gesichert werden muss: geändert und nicht unberührt leer.
     * Wie auf dem Desktop zählt jedes Kopffeld, auch ein Betreff allein; die
     * Signatur allein zählt nicht.
     */
    private fun lohnt(
        inhalt: Entwurfsinhalt,
        auchLeer: Boolean,
    ): Boolean {
        val unberuehrt = gesichert == null && ohneInhalt(inhalt)
        return inhalt != gesichert && (auchLeer || !unberuehrt)
    }

    private companion object {
        const val PAUSE_MS = 800L
    }
}
