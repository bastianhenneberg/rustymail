package de.rustymail.app.einstellungen

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import de.rustymail.app.R
import de.rustymail.app.einrichten.Kontoformular
import de.rustymail.app.einrichten.aenderung
import de.rustymail.app.einrichten.formular
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.schreiben.editor.Schreibeditor
import de.rustymail.app.schreiben.editor.Schreibhilfe
import de.rustymail.app.ui.Texts
import de.rustymail.core.AccountArea
import de.rustymail.core.AccountChange
import de.rustymail.core.AuthMethod
import de.rustymail.core.ComposeImage
import de.rustymail.core.CoreException
import de.rustymail.core.DraftFile
import de.rustymail.core.Health
import de.rustymail.core.MailProtocol
import de.rustymail.core.NewAccount
import de.rustymail.core.Signature
import de.rustymail.core.SignatureKind
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class KontoZustand(
    /** `null`, solange die Einstellungen kommen. */
    val formular: Kontoformular? = null,
    val beschriftung: String = "",
    /** What the account is for (#12062). Applies with "Speichern". */
    val area: AccountArea = AccountArea.PRIVATE,
    val signatur: String = "",
    /** Text oder HTML (#11448). Gilt erst mit „Speichern“. */
    val signaturart: SignatureKind = SignatureKind.TEXT,
    /**
     * Die HTML-Signatur im Editor (#11455): bearbeitet wie eine Mail,
     * gespeichert als Schreibdokument. `null`, solange sie lädt.
     */
    val editor: Schreibeditor? = null,
    /** Neue Mails dieses Kontos beginnen formatiert (sonst als reiner Text). */
    val formatiert: Boolean = true,
    /** Die gespeicherte HTML-Signatur, für Vorschau und „Bilder übernehmen“. */
    val htmlSignatur: Signature? = null,
    /** Was beim letzten Übernehmen entfernt oder abgelehnt wurde. */
    val hinweise: List<String> = emptyList(),
    val signaturLaeuft: Boolean = false,
    /** Browser-Anmeldung: Server und Passwort sind dann nicht zu ändern. */
    val browseranmeldung: Boolean = false,
    val prueft: Boolean = false,
    /** Was „Verbindung prüfen“ ergab — für das Formular, wie es dasteht. */
    val pruefung: Pruefung? = null,
    val laeuft: Boolean = false,
    val meldung: String? = null,
    /** Gespeichert oder entfernt: Die Oberfläche geht zurück. */
    val fertig: Fertig? = null,
)

/** Das Ergebnis einer Prüfung, in einem Satz. */
data class Pruefung(
    val gut: Boolean,
    val text: String,
)

enum class Fertig { GESPEICHERT, ENTFERNT }

/**
 * Ein Konto bearbeiten: Name, Server, Passwort (leer: bleibt), Signatur —
 * oder es entfernen. Ein anderer Server leert im Kern den Bestand des Kontos.
 */
@Suppress("TooManyFunctions") // One function per field of the form.
class KontoViewModel(
    private val quelle: KernQuelle,
    private val kontoId: String,
    private val hilfe: Schreibhilfe = Schreibhilfe.Kern,
    private val texts: Texts,
    /** What has to happen at the server while the login still exists. */
    private val beforeRemoval: suspend (String) -> Unit = {},
) : ViewModel() {
    private val zustandFluss = MutableStateFlow(KontoZustand())
    val zustand: StateFlow<KontoZustand> = zustandFluss.asStateFlow()
    private var anmeldeart = AuthMethod.PASSWORD
    private var storedArea = AccountArea.PRIVATE

    init {
        viewModelScope.launch {
            try {
                val einstellungen = quelle.kern().accountSettings(kontoId)
                anmeldeart = einstellungen.connection.authMethod
                storedArea = einstellungen.area
                zustandFluss.update {
                    it.copy(
                        formular = formular(einstellungen),
                        beschriftung = einstellungen.label,
                        area = einstellungen.area,
                        signatur = einstellungen.signature.orEmpty(),
                        browseranmeldung = einstellungen.connection.provider != null,
                    )
                }
                val signatur = quelle.kern().signature(kontoId)
                val formatiert = quelle.kern().composeFormat(kontoId)
                zustandFluss.update {
                    it.copy(
                        signaturart = signatur.kind,
                        editor = editorFuer(signatur, hilfe),
                        htmlSignatur = signatur.takeIf { s -> s.html != null },
                        formatiert = formatiert,
                    )
                }
            } catch (fehler: CoreException) {
                zustandFluss.update { it.copy(meldung = texts.coreError(fehler)) }
            }
        }
    }

    fun aendern(aenderung: (Kontoformular) -> Kontoformular) =
        zustandFluss.update {
            it.copy(formular = it.formular?.let(aenderung), pruefung = null, meldung = null)
        }

    fun beschriftungAendern(text: String) = zustandFluss.update { it.copy(beschriftung = text) }

    fun chooseArea(area: AccountArea) = zustandFluss.update { it.copy(area = area) }

    fun signaturAendern(text: String) = zustandFluss.update { it.copy(signatur = text) }

    fun signaturartWaehlen(art: SignatureKind) = zustandFluss.update { it.copy(signaturart = art) }

    fun formatiertWaehlen(formatiert: Boolean) = zustandFluss.update { it.copy(formatiert = formatiert) }

    /**
     * „HTML einfügen“ oder „Aus Datei laden“: Der Kern bereinigt, das
     * Ergebnis steht danach bearbeitbar im Editor (Rückgängig holt das
     * Vorige zurück). Gespeichert wird erst mit „Speichern“.
     */
    fun htmlImportieren(html: String) {
        val editor = zustandFluss.value.editor ?: return
        val einfuegung = hilfe.einfuegen(html)
        editor.laden(einfuegung.document, einfuegung.images)
        zustandFluss.update { it.copy(signaturart = SignatureKind.HTML, hinweise = einfuegung.hints) }
    }

    fun bildEinfuegen(datei: DraftFile) {
        val editor = zustandFluss.value.editor ?: return
        try {
            editor.bildEinfuegen(hilfe.bildVorbereiten(datei))
        } catch (fehler: CoreException) {
            zustandFluss.update { it.copy(hinweise = listOf(texts.coreError(fehler))) }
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
                val signatur = quelle.kern().adoptSignatureImages(kontoId)
                zustandFluss.update {
                    it.copy(
                        signaturLaeuft = false,
                        editor = editorFuer(signatur, hilfe),
                        htmlSignatur = signatur.takeIf { s -> s.html != null },
                        hinweise = signatur.hints,
                    )
                }
            } catch (fehler: CoreException) {
                zustandFluss.update { it.copy(signaturLaeuft = false, hinweise = listOf(texts.coreError(fehler))) }
            }
        }
    }

    /**
     * Prüft, was im Formular steht, vor dem Speichern; ein leeres Passwort
     * heißt: das gespeicherte. Im Browser angemeldete Konten haben hier kein
     * Formular, dort prüft der Kern den gespeicherten Zugang.
     */
    fun pruefen() {
        val stand = zustandFluss.value
        val formular = stand.formular?.takeUnless { stand.prueft } ?: return
        zustandFluss.update { it.copy(prueft = true, pruefung = null) }
        viewModelScope.launch {
            val ergebnis =
                try {
                    val kern = quelle.kern()
                    val gesundheit =
                        if (stand.browseranmeldung) {
                            kern.checkConnection(kontoId)
                        } else {
                            val aenderung = aenderung(texts, formular, stand.beschriftung, anmeldeart)
                            kern.checkDraft(pruefentwurf(aenderung), kontoId)
                        }
                    pruefung(texts, gesundheit, formular.protokoll)
                } catch (fehler: CoreException) {
                    Pruefung(gut = false, texts.coreError(fehler))
                }
            zustandFluss.update {
                // Wer inzwischen weitergetippt hat, bekäme eine Antwort auf das alte Formular.
                it.copy(prueft = false, pruefung = ergebnis.takeIf { _ -> it.formular == formular })
            }
        }
    }

    fun speichern() {
        val stand = zustandFluss.value
        val formular = stand.formular?.takeUnless { stand.laeuft } ?: return
        val aenderung =
            try {
                aenderung(texts, formular, stand.beschriftung, anmeldeart)
            } catch (fehler: CoreException.InvalidInput) {
                zustandFluss.update { it.copy(meldung = fehler.reason) }
                return
            }
        zustandFluss.update { it.copy(laeuft = true) }
        viewModelScope.launch {
            try {
                val kern = quelle.kern()
                kern.editAccount(kontoId, aenderung)
                // Only a choice somebody made: the core may hold an area this version does not know.
                if (stand.area != storedArea) {
                    kern.setAccountArea(kontoId, stand.area)
                    storedArea = stand.area
                }
                kern.setSignature(kontoId, stand.signatur.ifBlank { null })
                // Die Klartext-Signatur bleibt in jedem Fall stehen; welche gilt, sagt die Art.
                val editor = stand.editor
                if (stand.signaturart == SignatureKind.HTML && editor != null) {
                    val neue = editor.neueBilder()
                    kern.setSignatureDocument(kontoId, editor.dokument(), neue)
                    editor.bilderAbgelegt(neue)
                } else {
                    kern.setSignatureKind(kontoId, SignatureKind.TEXT)
                }
                kern.setComposeFormat(kontoId, stand.formatiert)
                zustandFluss.update { it.copy(laeuft = false, fertig = Fertig.GESPEICHERT) }
            } catch (fehler: CoreException) {
                zustandFluss.update { it.copy(laeuft = false, meldung = texts.coreError(fehler)) }
            }
        }
    }

    fun entfernen() {
        zustandFluss.update { it.copy(laeuft = true) }
        viewModelScope.launch {
            try {
                beforeRemoval(kontoId)
                quelle.kern().removeAccount(kontoId)
                zustandFluss.update { it.copy(laeuft = false, fertig = Fertig.ENTFERNT) }
            } catch (fehler: CoreException) {
                zustandFluss.update { it.copy(laeuft = false, meldung = texts.coreError(fehler)) }
            }
        }
    }
}

/** Die gespeicherte Signatur im Editor; ohne HTML ein leeres Dokument. */
private fun editorFuer(
    signatur: Signature,
    hilfe: Schreibhilfe,
): Schreibeditor {
    val html = signatur.html
    val dokument = if (html.isNullOrBlank()) hilfe.neuesDokument(null) else hilfe.ausHtml(html)
    val bilder = signatur.images.map { ComposeImage(it.contentId, it.fileName, it.mediaType, it.content) }
    return Schreibeditor(dokument, bilder, verweisPruefen = hilfe::verweis, suggestLink = hilfe::suggestLink)
}

private fun pruefentwurf(aenderung: AccountChange) =
    NewAccount(
        label = aenderung.label,
        address = aenderung.address,
        senderName = aenderung.senderName,
        protocol = aenderung.protocol,
        connection = aenderung.connection,
        secret = aenderung.secret.orEmpty(),
    )

private fun pruefung(
    texts: Texts,
    gesundheit: Health,
    protokoll: MailProtocol,
): Pruefung =
    when (gesundheit) {
        is Health.Broken -> {
            Pruefung(gut = false, gesundheit.reason)
        }

        is Health.Degraded -> {
            Pruefung(gut = false, gesundheit.reason)
        }

        is Health.LoginRequired -> {
            Pruefung(gut = false, gesundheit.reason)
        }

        // Der Kern antwortet auf eine Prüfung nie mit „unbekannt“.
        Health.Good, Health.Unknown -> {
            val satz = if (protokoll == MailProtocol.JMAP) R.string.login_works else R.string.login_works_in_and_out
            Pruefung(gut = true, texts.get(satz))
        }
    }
