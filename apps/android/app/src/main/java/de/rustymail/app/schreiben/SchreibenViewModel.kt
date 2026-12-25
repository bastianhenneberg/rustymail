package de.rustymail.app.schreiben

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.R
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.lesen.SuggestedReply
import de.rustymail.app.navigation.Schreibauftrag
import de.rustymail.app.schreiben.editor.Schreibeditor
import de.rustymail.app.schreiben.editor.Schreibhilfe
import de.rustymail.app.ui.Texts
import de.rustymail.core.AttachmentInfo
import de.rustymail.core.ComposeDocument
import de.rustymail.core.ComposeImage
import de.rustymail.core.ComposeKind
import de.rustymail.core.CoreException
import de.rustymail.core.CoreInterface
import de.rustymail.core.DraftContent
import de.rustymail.core.DraftFile
import de.rustymail.core.Signature
import de.rustymail.core.SignatureKind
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
    val inhalt: DraftContent? = null,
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
    val signatur: Signature? = null,
    /**
     * Formatiert geschrieben: der Editor. `null` heisst „Nur Text“ — dann
     * gilt [Entwurfsinhalt.text] aus dem einfachen Textfeld.
     */
    val editor: Schreibeditor? = null,
    /** Beim Wechsel zu „Nur Text“ ginge Formatierung verloren: erst fragen. */
    val nurTextFragen: Boolean = false,
    /** What goes with the mail, as the core holds it for the draft. */
    val attachments: List<AttachmentInfo> = emptyList(),
    /** The text is a suggested reply by this source, until closed. */
    val suggestedBy: String? = null,
    /** Gaps in the plain text; the formatted editor knows its own. */
    val plainGaps: List<IntRange> = emptyList(),
    /** A revision was just adopted and nothing has changed since: it can be taken back at once. */
    val revision: Revision? = null,
)

/** An adopted revision. [plainBefore]: the text before, in „Nur Text“; the editor has its own undo. */
data class Revision(
    val plainBefore: String?,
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
    private val texts: Texts,
    private val hilfe: Schreibhilfe = Schreibhilfe.Kern,
    /** The form opens with this suggestion above signature and quote. */
    suggested: SuggestedReply? = null,
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(SchreibenZustand())
    val zustand: StateFlow<SchreibenZustand> = zustandFluss.asStateFlow()

    /** The draft for the assistant. It reads and replaces text, nothing else. */
    internal val draft =
        object : WritingDraft {
            override val accountId get() = zustandFluss.value.inhalt?.accountId

            override fun document() =
                zustandFluss.value.let { it.editor?.dokument() ?: hilfe.ausText(it.inhalt?.text.orEmpty()) }

            // The plain field does not tell its selection: always the whole own text.
            override fun selection() = zustandFluss.value.editor?.selection()

            override fun replace(document: ComposeDocument) {
                val editor = zustandFluss.value.editor
                val before =
                    zustandFluss.value.inhalt
                        ?.text
                        .orEmpty()
                if (editor != null) editor.revise(document) else plainText(revisedPlainText(before, document, hilfe))
                zustandFluss.update { it.copy(revision = Revision(before.takeIf { editor == null })) }
            }
        }
    val writing = WritingAssistant(quelle, viewModelScope, texts, hilfe, draft)

    private var entwurfId: String? = null
    private var stand = 0L
    private var gesichert: DraftContent? = null
    private var sichernPlan: Job? = null
    private val sichernSperre = Mutex()

    init {
        viewModelScope.launch {
            try {
                val kern = quelle.kern()
                when (auftrag) {
                    is Schreibauftrag.Vorlage -> {
                        val vorlage = kern.composeTemplate(auftrag.kontoId, auftrag.art, auftrag.bezugNachrichtId)
                        entwurfId = vorlage.draftId
                        val zitat = vorlage.quote?.let { zitatEinleiten(texts, vorlage.kind, it) }
                        // Formatiert: das Original als Dokument, beim Antworten eine Zitatebene tiefer.
                        val dokument =
                            if (!vorlage.formatted) {
                                null
                            } else {
                                vorlage.quote?.let {
                                    hilfe.zitatDokument(
                                        antwort = vorlage.kind != ComposeKind.FORWARD,
                                        signatur = vorlage.signature,
                                        einleitung = zitatKopf(texts, vorlage.kind, it),
                                        original = it.document,
                                    )
                                } ?: hilfe.neuesDokument(vorlage.signature)
                            }
                        zustandFluss.update {
                            it.copy(
                                inhalt =
                                    DraftContent(
                                        accountId = vorlage.accountId,
                                        kind = vorlage.kind,
                                        referenceLocalId = vorlage.referenceLocalId,
                                        to = adressfeld(vorlage.to),
                                        cc = adressfeld(vorlage.cc),
                                        bcc = "",
                                        subject = vorlage.subject,
                                        text = vorbelegung(vorlage.signature, zitat),
                                        withSignature = vorlage.htmlSignature,
                                        document = null,
                                    ),
                                editor = dokument?.let { d -> neuerEditor(d, emptyList()) },
                            )
                        }
                        suggested?.let(::adoptSuggestion)
                        if (vorlage.htmlSignature) signaturLaden(kern, vorlage.accountId)
                    }

                    is Schreibauftrag.Entwurf -> {
                        val entwurf = kern.openDraft(auftrag.ordnerId, auftrag.schluessel)
                        entwurfId = entwurf.id
                        stand = entwurf.state
                        gesichert = entwurf.content
                        zustandFluss.update {
                            it.copy(
                                inhalt = entwurf.content.copy(document = null),
                                versandUnklarSeit = entwurf.sendingUnclearSince,
                                fortgesetzt = true,
                                attachments = entwurf.attachments,
                                editor = entwurf.content.document?.let { d -> neuerEditor(d, entwurf.images) },
                                plainGaps = plainGaps(entwurf.content.text, hilfe),
                            )
                        }
                        signaturLaden(kern, entwurf.content.accountId)
                    }
                }
            } catch (fehler: CoreException) {
                zustandFluss.update { it.copy(meldung = texts.coreError(fehler)) }
            }
        }
    }

    /** Ohne Signatur bleibt die Maske benutzbar: Die Vorschau fehlt dann, mehr nicht. */
    private suspend fun signaturLaden(
        kern: CoreInterface,
        kontoId: String,
    ) {
        val signatur =
            try {
                kern.signature(kontoId)
            } catch (_: CoreException) {
                return
            }
        if (signatur.kind == SignatureKind.HTML && signatur.html != null) {
            zustandFluss.update { it.copy(signatur = signatur) }
        }
    }

    private fun neuerEditor(
        dokument: ComposeDocument,
        bilder: List<ComposeImage>,
    ) = Schreibeditor(
        dokument,
        bilder,
        beiAenderung = {
            revisionShown()
            spaeterSichern()
        },
        verweisPruefen = hilfe::verweis,
        suggestLink = hilfe::suggestLink,
        gapsOf = hilfe::documentGaps,
    )

    /** An ordinary change: it is saved with the draft and can be undone. */
    private fun adoptSuggestion(reply: SuggestedReply) {
        val editor = zustandFluss.value.editor
        if (editor != null) {
            editor.insertAtTop(hilfe.ausText(reply.text))
        } else {
            plainText(
                reply.text +
                    zustandFluss.value.inhalt
                        ?.text
                        .orEmpty(),
            )
        }
        zustandFluss.update { it.copy(suggestedBy = reply.origin) }
    }

    private fun plainText(text: String) = aendern { it.copy(text = text) }

    fun closeSuggestionLabel() = zustandFluss.update { it.copy(suggestedBy = null) }

    /** „Rückgängig“ right after „Übernehmen“. */
    fun undoRevision() {
        val revision = zustandFluss.value.revision ?: return
        if (revision.plainBefore == null) {
            zustandFluss.value.editor?.rueckgaengig()
        } else {
            plainText(revision.plainBefore)
        }
        revisionShown()
    }

    fun revisionShown() = zustandFluss.update { it.copy(revision = null) }

    /** Kopffelder und, bei „Nur Text“, der Text. Der formatierte Text steht im Editor. */
    fun aendern(aenderung: (DraftContent) -> DraftContent) {
        val inhalt = zustandFluss.value.inhalt ?: return
        val neu = aenderung(inhalt)
        zustandFluss.update {
            if (neu.text == inhalt.text) {
                it.copy(inhalt = neu, meldung = null)
            } else {
                it.copy(inhalt = neu, meldung = null, plainGaps = plainGaps(neu.text, hilfe), revision = null)
            }
        }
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
        zustandFluss.update {
            it.copy(
                inhalt = it.inhalt?.copy(text = text),
                editor = null,
                plainGaps = plainGaps(text, hilfe),
                revision = null,
            )
        }
        spaeterSichern()
    }

    /** HTML aus der Zwischenablage, bereinigt vom Kern. Was er entfernt hat, sagt er. */
    fun htmlEinfuegen(html: String) {
        val editor = zustandFluss.value.editor ?: return
        val einfuegung = hilfe.einfuegen(html)
        editor.einfuegen(einfuegung.document, einfuegung.images)
        einfuegung.hints.firstOrNull()?.let { hinweis -> zustandFluss.update { it.copy(meldung = hinweis) } }
    }

    fun bildEinfuegen(datei: DraftFile) {
        val editor = zustandFluss.value.editor ?: return
        try {
            editor.bildEinfuegen(hilfe.bildVorbereiten(datei))
        } catch (fehler: CoreException) {
            zustandFluss.update { it.copy(meldung = texts.coreError(fehler)) }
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
        if (inhalt.kind != ComposeKind.FORWARD && ohneEigenenText(inhalt.kind, inhalt.text)) {
            zustandFluss.update { it.copy(meldung = texts.get(R.string.message_empty)) }
            return
        }
        sichernPlan?.cancel()
        zustandFluss.update { it.copy(laeuft = true, meldung = null) }
        viewModelScope.launch {
            try {
                // Gesendet wird, was gesichert ist — also erst sichern.
                sichern(auchLeer = true)
                quelle.kern().sendDraft(entwurfId ?: return@launch)
                zustandFluss.update { it.copy(laeuft = false, fertig = true, ergebnis = texts.get(R.string.sent_done)) }
            } catch (fehler: CoreException.SendingUnclear) {
                zustandFluss.update { it.copy(laeuft = false, versandUnklarSeit = fehler.since) }
            } catch (fehler: CoreException) {
                // Die Maske bleibt offen: Wer sie bei einer Ablehnung schliesst,
                // verliert den Text.
                zustandFluss.update { it.copy(laeuft = false, meldung = texts.coreError(fehler)) }
            }
        }
    }

    /** Die Antwort auf „Ob die Mail rausging, ist unklar". */
    fun versandKlaeren(gesendet: Boolean) {
        val id = entwurfId ?: return
        zustandFluss.update { it.copy(versandUnklarSeit = null) }
        viewModelScope.launch {
            try {
                quelle.kern().resolveDraftSubmission(id, gesendet)
                if (gesendet) {
                    zustandFluss.update { it.copy(fertig = true, ergebnis = texts.get(R.string.treated_as_sent)) }
                } else {
                    senden()
                }
            } catch (fehler: CoreException) {
                zustandFluss.update { it.copy(meldung = texts.coreError(fehler)) }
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
                    quelle.kern().discardDraft(id)
                    val kontoId = zustandFluss.value.inhalt?.accountId
                    if (kontoId != null) zumServer(kontoId)
                }
                zustandFluss.update { it.copy(fertig = true, ergebnis = texts.get(R.string.discarded)) }
            } catch (fehler: CoreException) {
                zustandFluss.update { it.copy(meldung = texts.coreError(fehler)) }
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
                quelle.kern().syncDrafts(kontoId)
            } catch (_: CoreException) {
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
    fun attach(dateien: List<DraftFile>) {
        if (dateien.isEmpty()) return
        attachmentCall { kern, id ->
            sichern(auchLeer = true)
            kern.attachToDraft(id, dateien)
        }
    }

    fun removeAttachment(anhangId: String) = attachmentCall { kern, id -> kern.removeDraftAttachment(id, anhangId) }

    private fun attachmentCall(call: suspend (CoreInterface, String) -> List<AttachmentInfo>) {
        val id = entwurfId ?: return
        viewModelScope.launch {
            try {
                val attachments = call(quelle.kern(), id)
                zustandFluss.update { it.copy(attachments = attachments) }
            } catch (fehler: CoreException) {
                zustandFluss.update { it.copy(meldung = texts.coreError(fehler)) }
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
        } catch (fehler: CoreException) {
            zustandFluss.update { it.copy(meldung = texts.get(R.string.not_saved_reason, texts.coreError(fehler))) }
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
            val attachments = kern.saveDraft(id, stand, inhalt)
            gesichert = inhalt
            // A forward brings the original's attachments with its first save.
            zustandFluss.update { it.copy(attachments = attachments) }
            // Wie auf dem Desktop: Die Bilder gehen nach dem Speichern zum
            // Entwurf, den es erst dann sicher gibt; gesendet wird danach.
            val editor = zustandFluss.value.editor
            val neue = editor?.neueBilder().orEmpty()
            if (neue.isNotEmpty()) {
                kern.saveDraftImages(id, neue)
                editor?.bilderAbgelegt(neue)
            }
        }
    }

    /** Der Inhalt samt Text und Dokument aus dem Editor — so, wie er gespeichert wird. */
    private fun vollstaendig(inhalt: DraftContent): DraftContent {
        val editor = zustandFluss.value.editor ?: return inhalt.copy(document = null)
        val dokument = editor.dokument()
        return inhalt.copy(text = hilfe.alsText(dokument), document = dokument)
    }

    /**
     * Ob [inhalt] gesichert werden muss: geändert und nicht unberührt leer.
     * Wie auf dem Desktop zählt jedes Kopffeld, auch ein Betreff allein; die
     * Signatur allein zählt nicht.
     */
    private fun lohnt(
        inhalt: DraftContent,
        auchLeer: Boolean,
    ): Boolean {
        val unberuehrt = gesichert == null && ohneInhalt(inhalt)
        return inhalt != gesichert && (auchLeer || !unberuehrt)
    }

    private companion object {
        const val PAUSE_MS = 800L
    }
}
