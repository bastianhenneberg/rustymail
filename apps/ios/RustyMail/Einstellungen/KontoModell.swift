import Foundation
import Observation
@preconcurrency import RustyMailKern

/// Ein Konto bearbeiten: Name, Server, Passwort (leer: bleibt), Signatur —
/// oder es entfernen. Ein anderer Server leert im Kern den Bestand des Kontos.
@MainActor
@Observable
final class KontoModell {
    enum Fertig: Equatable { case gespeichert, entfernt }

    /// `nil`, solange die Einstellungen kommen.
    private(set) var formular: Kontoformular?
    var beschriftung = ""
    /// What the account is for (#12062). Applies with "Speichern".
    var area: AccountArea = .private
    /// Die Signatur im selben Editor wie die Mail (#11456): fett, Links,
    /// Bilder, bewahrte Tabellen. Gespeichert wird sie als HTML-Signatur.
    let signaturEditor = EditorSteuerung()
    /// Neue Mails formatiert schreiben (sonst „Nur Text“).
    var formatiert = true
    /// Which signature applies, plain text or formatted — as on Android. The
    /// other one stays stored.
    var signatureKind: SignatureKind = .text
    /// The plain-text signature, edited in a simple field.
    var plainSignature = ""
    private var loadedKind: SignatureKind = .text
    private var loadedPlain = ""
    /// Was beim letzten Laden oder Einsetzen der Signatur bekannt wurde.
    private(set) var signaturHinweise: [String] = []
    /// Bilder der Signatur, die noch von fremden Servern kämen.
    private(set) var fremdeBilder: UInt32 = 0
    /// Der Editor wurde berührt: Nur dann wird die Signatur neu gespeichert —
    /// eine Klartext-Signatur, die niemand anfasst, bleibt Klartext.
    private(set) var signaturGeaendert = false
    /// Browser-Anmeldung: Server und Passwort sind dann nicht zu ändern.
    private(set) var browseranmeldung = false
    private(set) var laeuft = false
    var meldung: String?
    private(set) var fertig: Fertig?

    let kontoId: String
    private let quelle: any KernQuelle
    private var anmeldeart: AuthMethod = .password
    private var formatiertGeladen = true
    private var loadedArea: AccountArea = .private

    init(quelle: any KernQuelle, kontoId: String) {
        self.quelle = quelle
        self.kontoId = kontoId
        signaturEditor.geaendert = { [weak self] in self?.signaturGeaendert = true }
    }

    func laden() async {
        guard formular == nil else { return }
        do {
            let einstellungen = try await quelle.kern().kontoEinstellungen(kontoId: kontoId)
            anmeldeart = einstellungen.connection.authMethod
            formular = RustyMail.formular(aus: einstellungen)
            beschriftung = einstellungen.label
            area = einstellungen.area
            loadedArea = area
            browseranmeldung = einstellungen.connection.provider != nil
            let kern = try await quelle.kern()
            signaturZeigen(try await kern.signatur(kontoId: kontoId), klartext: einstellungen.signature)
            formatiert = try await kern.schreibweise(kontoId: kontoId)
            formatiertGeladen = formatiert
        } catch {
            meldung = errorText(error)
        }
    }

    func aendern(_ aenderung: (inout Kontoformular) -> Void) {
        guard var neu = formular else { return }
        aenderung(&neu)
        formular = neu
        meldung = nil
    }

    func speichern() async {
        guard let formular, !laeuft else { return }
        let aenderung: AccountChange
        do {
            aenderung = try RustyMail.aenderung(aus: formular, beschriftung: beschriftung, anmeldeart: anmeldeart)
        } catch {
            meldung = errorText(error)
            return
        }
        laeuft = true
        defer { laeuft = false }
        do {
            let kern = try await quelle.kern()
            try await kern.kontoBearbeiten(kontoId: kontoId, aenderung: aenderung)
            // Only a choice somebody made: the core may hold an area this version does not know.
            if area != loadedArea {
                try await kern.setAccountArea(accountId: kontoId, area: area)
                loadedArea = area
            }
            if signatureKind == .text {
                if plainSignature != loadedPlain {
                    let text = plainSignature.trimmingCharacters(in: .whitespacesAndNewlines)
                    try await kern.signaturSetzen(kontoId: kontoId, signatur: text.isEmpty ? nil : plainSignature)
                    loadedPlain = plainSignature
                }
                if loadedKind != .text {
                    _ = try await kern.signaturArtSetzen(kontoId: kontoId, art: .text)
                    loadedKind = .text
                }
            } else if signaturGeaendert || loadedKind != .html {
                // Storing the document switches the account to formatted.
                let bilder = signaturEditor.neueBilderNehmen()
                do {
                    _ = try await kern.signaturDokumentSetzen(kontoId: kontoId, dokument: signaturEditor.dokument(), bilder: bilder)
                } catch {
                    signaturEditor.neueBilderZurueck(bilder)
                    throw error
                }
                signaturGeaendert = false
                loadedKind = .html
            }
            if formatiert != formatiertGeladen {
                try await kern.schreibweiseSetzen(kontoId: kontoId, formatiert: formatiert)
                formatiertGeladen = formatiert
            }
            fertig = .gespeichert
        } catch {
            meldung = errorText(error)
        }
    }

    /// „HTML einfügen“ und „Aus Datei laden“: Der Kern bereinigt und
    /// speichert; danach steht das Ergebnis bearbeitbar im Editor. Was er
    /// nicht abbilden kann (Tabellen), bleibt als bewahrter Block.
    func signaturHtmlEinsetzen(_ html: String) async {
        guard !html.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, !laeuft else { return }
        laeuft = true
        defer { laeuft = false }
        do {
            signaturZeigen(try await quelle.kern().htmlSignaturSetzen(kontoId: kontoId, html: html), klartext: nil)
        } catch {
            meldung = errorText(error)
        }
    }

    /// Bilder, die die Signatur noch von fremden Servern holt, einbetten.
    func signaturBilderUebernehmen() async {
        guard !laeuft else { return }
        laeuft = true
        defer { laeuft = false }
        do {
            let kern = try await quelle.kern()
            // Erst den Stand im Editor sichern, sonst holte es die Bilder zu einem älteren.
            if signaturGeaendert {
                let bilder = signaturEditor.neueBilderNehmen()
                _ = try await kern.signaturDokumentSetzen(kontoId: kontoId, dokument: signaturEditor.dokument(), bilder: bilder)
            }
            signaturZeigen(try await kern.signaturBilderUebernehmen(kontoId: kontoId), klartext: nil)
        } catch {
            meldung = errorText(error)
        }
    }

    private func signaturZeigen(_ signatur: Signature, klartext: String?) {
        let bilder = Dictionary(signatur.images.map { ($0.contentId, $0.content) }, uniquingKeysWith: { erstes, _ in erstes })
        let dokument: ComposeDocument
        if signatur.kind == .html, let html = signatur.html, !html.isEmpty {
            dokument = composeDocumentFromHtml(html: html)
        } else {
            dokument = composeDocumentFromText(text: signatur.text ?? klartext ?? "")
        }
        signaturEditor.laden(dokument, bilder: bilder)
        signaturHinweise = signatur.hints
        fremdeBilder = signatur.remoteImages
        signaturGeaendert = false
        signatureKind = signatur.kind
        loadedKind = signatur.kind
        plainSignature = signatur.text ?? klartext ?? ""
        loadedPlain = plainSignature
    }

    func entfernen() async {
        laeuft = true
        defer { laeuft = false }
        do {
            try await quelle.kern().kontoEntfernen(kontoId: kontoId)
            fertig = .entfernt
        } catch {
            meldung = errorText(error)
        }
    }
}
