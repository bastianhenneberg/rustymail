import Foundation
import Observation
import UniformTypeIdentifiers
@preconcurrency import RustyMailKern

/// Schreiben, Antworten, Weiterleiten — immer über einen Entwurf: Er wird
/// nach jeder Pause im Tippen auf dem Gerät gesichert, und gesendet wird der
/// gesicherte Stand. Stirbt die App dabei, ist die Mail noch da.
@MainActor
@Observable
final class SchreibenModell {
    /// `nil`, solange Vorlage oder Entwurf noch kommen.
    private(set) var inhalt: DraftContent?
    private(set) var laeuft = false
    var meldung: String?
    /// Ein früherer Versand brach ab; die Person entscheidet (Zeitpunkt in ms).
    private(set) var versandUnklarSeit: Int64?
    /// Gesendet oder verworfen: Die Oberfläche geht zu.
    private(set) var fertig = false
    /// Nach dem Senden oder Verwerfen: was die Leiste kurz sagt.
    private(set) var ergebnis: String?
    /// Ein gespeicherter Entwurf, der weitergeschrieben wird.
    private(set) var fortgesetzt = false
    /// Die HTML-Signatur des Kontos, für die Vorschau unter dem Text.
    private(set) var htmlSignatur: Signature?
    /// Files that go with the mail — attached here or carried over when
    /// forwarding. Images in the text are not among them.
    private(set) var attachments: [AttachmentInfo] = []
    /// Attaching or removing is under way.
    private(set) var attaching = false

    /// Der formatierte Text (#11456). Wahr ist das Dokument, das er liefert;
    /// gilt nur, solange `formatiert`.
    let editor = EditorSteuerung()
    /// Mit `-rm-messen`: Messwerte des Tippens unter dem Text.
    var messen: Bool {
        editor.messen
    }

    /// Formatiert geschrieben (`inhalt.dokument` gesetzt) oder „Nur Text“.
    var formatiert: Bool {
        inhalt?.document != nil
    }

    /// An adopted revision that nothing has changed since: it can be taken back at once.
    struct Revision: Equatable {
        /// „Nur Text“: the text before. The editor has its own undo.
        let plainBefore: String?
    }

    /// The text is a suggested reply by this source, until closed.
    private(set) var suggestedBy: String?
    private(set) var revision: Revision?
    private var plainGapNames: [String] = []
    /// What is still to fill in, `[…]`.
    var gaps: [String] {
        formatiert ? editor.gaps : plainGapNames
    }

    private let quelle: any KernQuelle
    private let auftrag: Schreibauftrag
    private let pause: Duration
    private var entwurfId: String?
    private var stand: Int64 = 0
    private var gesichert: DraftContent?
    private var sichernPlan: Task<Void, Never>?
    /// Sicherungen nacheinander: Zwei gleichzeitige würden sich überholen.
    private var letzteSicherung: Task<Void, any Error>?

    init(quelle: any KernQuelle, auftrag: Schreibauftrag, pause: Duration = .milliseconds(800)) {
        self.quelle = quelle
        self.auftrag = auftrag
        self.pause = pause
        editor.geaendert = { [weak self] in self?.editorGeaendert() }
    }

    func laden() async {
        guard inhalt == nil else { return }
        do {
            let kern = try await quelle.kern()
            switch auftrag {
            case let .vorlage(kontoId, art, bezug, suggested):
                let vorlage = try await kern.schreibvorlage(kontoId: kontoId, art: art, bezugNachrichtId: bezug)
                entwurfId = vorlage.draftId
                // Formatiert: das Zitat als Dokument (Tabellen bewahrt), die
                // Klartext-Signatur als Zeilen. Sonst wie bisher Klartext.
                var dokument: ComposeDocument?
                if vorlage.formatted, let zitat = vorlage.quote {
                    dokument = quoteDocument(
                        response: vorlage.kind != .forward,
                        signature: vorlage.signature,
                        attribution: zitatKopf(vorlage.kind, zitat),
                        original: zitat.document
                    )
                } else if vorlage.formatted {
                    dokument = newDocument(signature: vorlage.signature)
                }
                inhalt = DraftContent(
                    accountId: vorlage.accountId,
                    kind: vorlage.kind,
                    referenceLocalId: vorlage.referenceLocalId,
                    to: adressfeld(vorlage.to),
                    cc: adressfeld(vorlage.cc),
                    bcc: "",
                    subject: vorlage.subject,
                    text: dokument.map { composeDocumentToText(document: $0) }
                        ?? vorbelegung(signatur: vorlage.signature, zitat: vorlage.quote.map { zitatEinleiten(vorlage.kind, $0) }),
                    // Eine HTML-Signatur des Kontos geht mit (#11448); die
                    // Maske kann sie je Mail abschalten. Eine Klartext-Signatur
                    // steht im Text und hängt nicht an diesem Feld.
                    withSignature: vorlage.htmlSignature,
                    document: dokument
                )
                attachments = vorlage.attachments.filter { !$0.inline }
                if let dokument { editor.laden(dokument, bilder: [:]) }
                if let suggested { adoptSuggestion(suggested) }
            case let .entwurf(ordnerId, schluessel):
                let entwurf = try await kern.entwurfOeffnen(ordnerId: ordnerId, schluessel: schluessel)
                entwurfId = entwurf.id
                stand = entwurf.state
                var geoeffnet = entwurf.content
                if let dokument = geoeffnet.document {
                    editor.laden(dokument, bilder: Dictionary(entwurf.images.map { ($0.contentId, $0.content) }, uniquingKeysWith: { erstes, _ in erstes }))
                    // Die Textfassung, wie sie beim Sichern entstünde — sonst
                    // gälte ein unberührt geschlossener Entwurf als geändert.
                    geoeffnet.document = editor.dokument()
                    geoeffnet.text = composeDocumentToText(document: editor.dokument())
                }
                gesichert = geoeffnet
                inhalt = geoeffnet
                if geoeffnet.document == nil { plainGapNames = plainGaps(geoeffnet.text) }
                versandUnklarSeit = entwurf.sendingUnclearSince
                attachments = entwurf.attachments.filter { !$0.inline }
                fortgesetzt = true
            }
            if inhalt?.withSignature == true, let kontoId = inhalt?.accountId {
                // Nur für die Vorschau: Fehlt sie, geht die Mail trotzdem.
                htmlSignatur = try? await kern.signatur(kontoId: kontoId)
            }
        } catch {
            meldung = errorText(error)
        }
    }

    /// Eine Änderung im Formular; gesichert wird nach einer Pause im Tippen.
    func aendern(_ aenderung: (inout DraftContent) -> Void) {
        guard let alt = inhalt else { return }
        var neu = alt
        aenderung(&neu)
        inhalt = neu
        meldung = nil
        if neu.text != alt.text {
            plainGapNames = plainGaps(neu.text)
            revision = nil
        }
        sichernSpaeter()
    }

    /// Der formatierte Text änderte sich. Gelesen wird er erst beim Sichern —
    /// bei jedem Tastendruck das ganze Dokument zu lesen, kostete bei langen
    /// Mails mehr, als das Tippen verträgt.
    func editorGeaendert() {
        guard formatiert else { return }
        meldung = nil
        revision = nil
        sichernSpaeter()
    }

    /// „Formatiert“ oder „Nur Text“ für diese Mail. Formatiert → Text nimmt
    /// die Textfassung (Listen als „- “, Links als „Text <url>“); zurück wird
    /// der Text ein Dokument ohne Formatierung — was einmal weg ist, kommt
    /// nicht wieder. Die Maske fragt deshalb vorher.
    func schreibweiseWechseln(formatiert neu: Bool) {
        guard var stand = inhalt, neu != formatiert else { return }
        if neu {
            let dokument = composeDocumentFromText(text: stand.text)
            stand.document = dokument
            editor.laden(dokument, bilder: [:])
        } else {
            let dokument = editor.dokument()
            stand.text = composeDocumentToText(document: dokument)
            stand.document = nil
            plainGapNames = plainGaps(stand.text)
        }
        inhalt = stand
        revision = nil
        sichernSpaeter()
    }

    /// Die HTML-Signatur für diese Mail an oder aus.
    func signaturMitsenden(_ an: Bool) {
        aendern { $0.withSignature = an }
    }

    // MARK: Assistant

    /// An ordinary change: it is saved with the draft and can be undone.
    private func adoptSuggestion(_ reply: SuggestedReply) {
        if formatiert {
            editor.insertAtTop(composeDocumentFromText(text: reply.text))
        } else {
            aendern { $0.text = reply.text + $0.text }
        }
        suggestedBy = reply.origin
    }

    func closeSuggestionLabel() {
        suggestedBy = nil
    }

    /// „Rückgängig“ right after „Übernehmen“.
    func undoRevision() {
        guard let revision else { return }
        if let before = revision.plainBefore {
            aendern { $0.text = before }
        } else {
            editor.zurueck()
        }
        revisionShown()
    }

    func revisionShown() {
        revision = nil
    }

    /// Holt den Stand des Editors ins Formular: Dokument und Textfassung.
    private func editorUebernehmen() {
        guard var stand = inhalt, stand.document != nil else { return }
        let dokument = editor.dokument()
        stand.document = dokument
        stand.text = composeDocumentToText(document: dokument)
        inhalt = stand
    }

    private func sichernSpaeter() {
        sichernPlan?.cancel()
        let pause = pause
        sichernPlan = Task {
            try? await Task.sleep(for: pause)
            guard !Task.isCancelled else { return }
            await self.sichernOderMelden()
        }
    }

    func senden() async {
        editorUebernehmen()
        guard let inhalt, !laeuft else { return }
        // Eine Weiterleitung trägt die alte Nachricht und darf ohne eigenen Text gehen.
        if inhalt.kind != .forward, ohneEigenenText(inhalt.kind, inhalt.text) {
            meldung = T.messageEmpty
            return
        }
        sichernPlan?.cancel()
        laeuft = true
        defer { laeuft = false }
        do {
            // Gesendet wird, was gesichert ist — also erst sichern.
            try await sichern(auchLeer: true)
            guard let entwurfId else { return }
            try await quelle.kern().entwurfSenden(entwurfId: entwurfId)
            ergebnis = T.sentDone
            fertig = true
        } catch CoreError.SendingUnclear(let seit) {
            versandUnklarSeit = seit
        } catch {
            // Die Maske bleibt offen: Wer sie bei einer Ablehnung schliesst, verliert den Text.
            meldung = errorText(error)
        }
    }

    /// Die Antwort auf „Ob die Mail rausging, ist unklar".
    func versandKlaeren(gesendet: Bool) async {
        guard let entwurfId else { return }
        versandUnklarSeit = nil
        do {
            try await quelle.kern().entwurfVersandKlaeren(entwurfId: entwurfId, gesendet: gesendet)
            if gesendet {
                ergebnis = T.treatedAsSent
                fertig = true
            } else {
                await senden()
            }
        } catch {
            meldung = errorText(error)
        }
    }

    func verwerfen() async {
        sichernPlan?.cancel()
        do {
            // Einen Entwurf, den es noch nicht gibt, gibt es auch nicht zu verwerfen.
            if let entwurfId, gesichert != nil {
                let kern = try await quelle.kern()
                try await kern.entwurfVerwerfen(entwurfId: entwurfId)
                // Die Serverkopie gleich mitnehmen, sonst läge sie bis zum
                // nächsten Abgleich noch in „Entwürfe“. Ohne Netz: später.
                if let kontoId = inhalt?.accountId {
                    Task.detached { try? await kern.entwuerfeAbgleichen(kontoId: kontoId) }
                }
            }
            ergebnis = T.discarded
            fertig = true
        } catch {
            meldung = errorText(error)
        }
    }

    /// Die Maske geht zu, ohne Senden oder Verwerfen: das Letzte noch sichern.
    /// Die Aufgabe hält das Modell, bis sie fertig ist.
    func schliessen() {
        sichernPlan?.cancel()
        guard !fertig else { return }
        Task { await self.sichernOderMelden() }
    }

    /// Die App geht in den Hintergrund: jetzt sichern, nicht erst nach der Pause.
    func sichernOderMelden() async {
        do {
            try await sichern()
        } catch {
            meldung = T.notSaved(errorText(error))
        }
    }

    /// Sichert den Stand, wenn er sich geändert hat. Eine Maske, in der noch
    /// niemand etwas geschrieben hat, ist kein Entwurf — ausser vor dem Senden.
    private func sichern(auchLeer: Bool = false) async throws {
        let vorher = letzteSicherung
        let jetzt = Task {
            _ = await vorher?.result
            try await self.sichernJetzt(auchLeer: auchLeer)
        }
        letzteSicherung = jetzt
        try await jetzt.value
    }

    private func sichernJetzt(auchLeer: Bool) async throws {
        editorUebernehmen()
        let bilder = formatiert ? editor.neueBilderNehmen() : []
        guard let inhalt, let entwurfId, lohnt(inhalt, auchLeer: auchLeer) || !bilder.isEmpty else {
            editor.neueBilderZurueck(bilder)
            return
        }
        stand += 1
        do {
            let kern = try await quelle.kern()
            attachments = try await kern.entwurfSpeichern(entwurfId: entwurfId, stand: stand, inhalt: inhalt).filter { !$0.inline }
            // Die Bilder im Text liegen beim Entwurf, nicht im Dokument.
            if !bilder.isEmpty {
                try await kern.entwurfBilderAblegen(entwurfId: entwurfId, bilder: bilder)
            }
        } catch {
            editor.neueBilderZurueck(bilder)
            throw error
        }
        gesichert = inhalt
    }

    /// Attaches files chosen by the person. The core attaches only to a saved
    /// draft and refuses beyond its size limit (25 MB); then nothing is attached.
    func attach(_ files: [URL]) async {
        guard let entwurfId, !files.isEmpty else { return }
        attaching = true
        defer { attaching = false }
        do {
            let dateien = try files.map(Self.readFile)
            try await sichern(auchLeer: true)
            attachments = try await quelle.kern().entwurfAnhaengen(entwurfId: entwurfId, dateien: dateien).filter { !$0.inline }
            meldung = nil
        } catch {
            meldung = T.notAttached(errorText(error))
        }
    }

    func removeAttachment(_ id: String) async {
        guard let entwurfId else { return }
        attaching = true
        defer { attaching = false }
        do {
            attachments = try await quelle.kern().entwurfAnhangEntfernen(entwurfId: entwurfId, anhangId: id).filter { !$0.inline }
        } catch {
            meldung = errorText(error)
        }
    }

    /// A file from the Files app lies outside the app: it may be read only
    /// while access is granted.
    private static func readFile(_ url: URL) throws -> DraftFile {
        let granted = url.startAccessingSecurityScopedResource()
        defer { if granted { url.stopAccessingSecurityScopedResource() } }
        let content = try Data(contentsOf: url, options: .mappedIfSafe)
        let type = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType
        return DraftFile(fileName: url.lastPathComponent, mediaType: type, content: content)
    }

    /// Geändert und nicht unberührt leer. Jedes Kopffeld zählt, auch ein
    /// Betreff allein; die Signatur allein zählt nicht.
    private func lohnt(_ inhalt: DraftContent, auchLeer: Bool) -> Bool {
        let unberuehrt = gesichert == nil && ohneInhalt(inhalt)
        return inhalt != gesichert && (auchLeer || !unberuehrt)
    }
}

/// The assistant reads and replaces text, nothing else.
extension SchreibenModell: WritingDraft {
    var accountId: String? {
        inhalt?.accountId
    }

    func document() -> ComposeDocument {
        formatiert ? editor.dokument() : composeDocumentFromText(text: inhalt?.text ?? "")
    }

    /// The plain field does not tell its selection: always the whole own text.
    func selection() -> DocumentRange? {
        formatiert ? editor.selection() : nil
    }

    func replace(_ document: ComposeDocument) {
        if formatiert {
            editor.revise(document)
            revision = Revision(plainBefore: nil)
        } else {
            let before = inhalt?.text ?? ""
            aendern { $0.text = revisedPlainText(before, document) }
            revision = Revision(plainBefore: before)
        }
    }
}
