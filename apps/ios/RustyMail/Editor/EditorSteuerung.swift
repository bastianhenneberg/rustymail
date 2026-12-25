import Observation
import QuartzCore
import UIKit
import UniformTypeIdentifiers
@preconcurrency import RustyMailKern

/// Was die SwiftUI-Seite vom Editor wissen will und was sie ihm sagt: den
/// Inhalt laden und lesen, Bilder, die Leiste, Fragen nach Link und Bild.
///
/// Ohne Ansicht hält sie den Text selbst — so prüfen ihn die Tests, und ein
/// Editor, der gerade nicht zu sehen ist, verliert nichts.
@MainActor
@Observable
final class EditorSteuerung {
    struct VerweisFrage: Identifiable {
        let id = UUID()
        let bereich: NSRange
        /// The link that is there already; empty if there is none.
        let ziel: String
        /// What stands in the field instead, as long as there is no link.
        var suggestion: String?
    }

    enum Bildquelle: Identifiable {
        case fotos, datei
        var id: Self { self }
    }

    /// Die Leiste fragt nach einem Link; SwiftUI zeigt das Feld.
    var verweisFrage: VerweisFrage?
    /// What was copied, for the suggestion. In tests a fixed text.
    @ObservationIgnored var copiedAddress: @MainActor () async -> String? = EditorSteuerung.copiedAddress
    /// Die Leiste will ein Bild; SwiftUI zeigt die Auswahl.
    var bildWahl: Bildquelle?
    /// Was die Person nach dem Einfügen wissen sollte (was die Bereinigung entfernte).
    var hinweis: String?
    /// Nur mit `-rm-messen`: Tastendruck → nächstes Bild, zusammengefasst.
    private(set) var messwerte = ""

    /// Bei jeder Änderung am Text (nicht beim Laden).
    @ObservationIgnored var geaendert: (@MainActor () -> Void)?
    @ObservationIgnored private(set) var bilder: [String: Data] = [:]
    /// Die Form eines leeren letzten Absatzes (`Abbildung.endform`).
    @ObservationIgnored var endform: Blockform?

    /// The gaps `[…]` still to fill in, as they stand in the text.
    private(set) var gaps: [String] = []
    @ObservationIgnored private var gapsLater: Task<Void, Never>?
    /// The assistant's entries, first in the toolbar; `nil` without a source.
    @ObservationIgnored var assistantMenu: UIMenu? {
        didSet { leiste?.assistant(assistantMenu) }
    }

    @ObservationIgnored private(set) weak var flaeche: Schreibflaeche?
    @ObservationIgnored private var vorrat = NSMutableAttributedString()
    @ObservationIgnored private var vorratAuswahl = NSRange(location: 0, length: 0)
    @ObservationIgnored private var eigenesRueckgaengig = UndoManager()
    @ObservationIgnored private var neue: [ComposeImage] = []
    @ObservationIgnored private var leiste: Werkzeugleiste?
    @ObservationIgnored private var vermittler: Vermittler?
    let messen = ProcessInfo.processInfo.arguments.contains("-rm-messen")
    @ObservationIgnored private var dauern: [Double] = []

    @ObservationIgnored private let schnappschuesse = Schnappschuesse()

    init() {
        // Ohne Ansicht gibt es keine Ereignisschleife, die Schritte schliesst.
        eigenesRueckgaengig.groupsByEvent = false
        schnappschuesse.fertig = { [weak self] anhang in self?.anhangNeuAuslegen(anhang) }
    }

    // MARK: Inhalt

    var text: NSMutableAttributedString {
        if let flaeche { return flaeche.textStorage }
        return vorrat
    }

    var auswahl: NSRange {
        get { flaeche?.selectedRange ?? vorratAuswahl }
        set {
            let begrenzt = NSRange(location: min(newValue.location, text.length), length: min(newValue.length, max(text.length - newValue.location, 0)))
            if let flaeche { flaeche.selectedRange = begrenzt } else { vorratAuswahl = begrenzt }
        }
    }

    private var rueckgaengig: UndoManager {
        flaeche?.undoManager ?? eigenesRueckgaengig
    }

    /// Setzt den Inhalt. Kein Rückgängig darüber hinweg.
    func laden(_ dokument: ComposeDocument, bilder: [String: Data]) {
        self.bilder = bilder
        neue = []
        endform = Abbildung.endform(dokument)
        let aufgebaut = Abbildung.aufbauen(dokument, bilder: bilder)
        if let flaeche {
            flaeche.textStorage.setAttributedString(aufgebaut)
            flaeche.selectedRange = NSRange(location: 0, length: 0)
            flaeche.undoManager?.removeAllActions()
            nachAuswahl()
            bewahrtAufnehmen()
        } else {
            vorrat = aufgebaut
            vorratAuswahl = NSRange(location: 0, length: 0)
        }
        eigenesRueckgaengig.removeAllActions()
        markGaps()
    }

    /// Der Stand als Dokument — die Wahrheit, die gespeichert wird.
    func dokument() -> ComposeDocument {
        Abbildung.lesen(text, endform: wirksameEndform)
    }

    /// Bilder, die seit dem letzten Mal eingefügt wurden: Sie gehören vor dem
    /// Speichern zum Entwurf (`entwurf_bilder_ablegen`).
    func neueBilderNehmen() -> [ComposeImage] {
        defer { neue = [] }
        return neue
    }

    /// Das Ablegen schlug fehl: beim nächsten Speichern noch einmal.
    func neueBilderZurueck(_ bilder: [ComposeImage]) {
        neue.insert(contentsOf: bilder, at: 0)
    }

    /// Die Form des leeren letzten Absatzes, falls es ihn gibt.
    private var wirksameEndform: Blockform? {
        let s = text.string as NSString
        guard s.length == 0 || s.hasSuffix("\n") else { return endform }
        return endform ?? (s.length > 0 ? Abbildung.blockform(text, s.length - 1) : .standard)
    }

    // MARK: Ansicht

    func verbinden(_ flaeche: Schreibflaeche, mitLeiste: Bool) {
        let vermittler = Vermittler(steuerung: self)
        self.vermittler = vermittler
        self.flaeche = flaeche
        flaeche.steuerung = self
        flaeche.delegate = vermittler
        flaeche.textStorage.delegate = vermittler
        flaeche.textLayoutManager?.delegate = vermittler
        if mitLeiste {
            let leiste = Werkzeugleiste(steuerung: self)
            self.leiste = leiste
            leiste.assistant(assistantMenu)
            flaeche.inputAccessoryView = leiste
        }
        flaeche.textStorage.setAttributedString(vorrat)
        flaeche.selectedRange = vorratAuswahl
        nachAuswahl()
        bewahrtAufnehmen()
    }

    /// Bewahrte Blöcke ohne Schnappschuss ablichten lassen; mit `neu` alle
    /// (die Erscheinung wechselte).
    func bewahrtAufnehmen(neu: Bool = false) {
        guard let flaeche, let fenster = flaeche.window else { return }
        if neu {
            flaeche.textStorage.enumerateAttribute(.attachment, in: NSRange(location: 0, length: flaeche.textStorage.length)) { wert, _, _ in
                (wert as? BewahrtAnhang)?.zuruecksetzen()
            }
        }
        let rand = flaeche.textContainerInset.left + flaeche.textContainerInset.right + 2 * flaeche.textContainer.lineFragmentPadding
        let sichtbar = flaeche.bounds.width > 100 ? flaeche.bounds.width : fenster.bounds.width - 32
        let breite = max(sichtbar - rand - 16, 120)
        schnappschuesse.aufnehmen(flaeche.textStorage, breite: breite, in: fenster, dunkel: flaeche.traitCollection.userInterfaceStyle == .dark)
    }

    /// Ein Schnappschuss kam an: TextKit fragt die Grösse eines Anhangs nur
    /// neu, wenn sein Zeichen als geändert gilt.
    private func anhangNeuAuslegen(_ anhang: BewahrtAnhang) {
        guard let flaeche else { return }
        let speicher = flaeche.textStorage
        var stelle: NSRange?
        speicher.enumerateAttribute(.attachment, in: NSRange(location: 0, length: speicher.length)) { wert, bereich, stop in
            if (wert as? BewahrtAnhang) === anhang {
                stelle = bereich
                stop.pointee = true
            }
        }
        guard let stelle else { return }
        speicher.beginEditing()
        speicher.edited(.editedAttributes, range: stelle, changeInLength: 0)
        speicher.endEditing()
    }

    func trennen(_ flaeche: Schreibflaeche) {
        guard self.flaeche === flaeche else { return }
        vorrat = NSMutableAttributedString(attributedString: flaeche.textStorage)
        vorratAuswahl = flaeche.selectedRange
        self.flaeche = nil
        flaeche.steuerung = nil
    }

    // MARK: Assistant

    /// The selection as the core counts it: blocks and UTF-16 units. `nil` without one.
    func selection() -> DocumentRange? {
        let auswahl = auswahl
        guard auswahl.length > 0 else { return nil }
        let blocks = Abbildung.blockRanges(text)
        func position(_ location: Int) -> (block: UInt32, offset: UInt32) {
            let block = blocks.lastIndex { $0.location <= location } ?? 0
            return (UInt32(block), UInt32(min(location - blocks[block].location, blocks[block].length)))
        }
        let from = position(auswahl.location)
        let until = position(NSMaxRange(auswahl))
        return DocumentRange(fromBlock: from.block, from: from.offset, untilBlock: until.block, until: until.offset)
    }

    /// Puts another version of the whole text in, as one step.
    func revise(_ document: ComposeDocument) {
        let neu = Abbildung.aufbauen(document, bilder: bilder)
        let marke = NSRange(location: min(NSMaxRange(auswahl), neu.length), length: 0)
        ersetzen(NSRange(location: 0, length: text.length), durch: neu, auswahl: marke, endform: Abbildung.endform(document))
    }

    /// A suggested reply at the very top, above signature and quote, as one step.
    func insertAtTop(_ document: ComposeDocument) {
        let neu = Abbildung.aufbauen(document, bilder: bilder)
        ersetzen(NSRange(location: 0, length: 0), durch: neu, auswahl: NSRange(location: 0, length: 0), endform: endform)
    }

    /// Marks the gaps in the text and lists them. Only a background: what is
    /// saved and sent does not know it.
    func markGaps() {
        gapsLater?.cancel()
        guard flaeche?.markedTextRange == nil else { return }
        let speicher = text
        let found = (speicher.string as NSString).range(of: "[").location == NSNotFound ? [] : documentGaps(document: dokument())
        guard !(found.isEmpty && gaps.isEmpty) else { return }
        let blocks = Abbildung.blockRanges(speicher)
        speicher.beginEditing()
        speicher.removeAttribute(.backgroundColor, range: NSRange(location: 0, length: speicher.length))
        for gap in found where Int(gap.block) < blocks.count {
            let range = NSRange(location: blocks[Int(gap.block)].location + Int(gap.from), length: Int(gap.until - gap.from))
            guard NSMaxRange(range) <= speicher.length else { continue }
            speicher.addAttribute(.backgroundColor, value: UIColor.systemOrange.withAlphaComponent(0.3), range: range)
        }
        speicher.endEditing()
        gaps = found.map(\.text)
    }

    /// After a pause: reading the whole document at every key would be felt in long mails.
    private func markGapsLater() {
        gapsLater?.cancel()
        gapsLater = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(300))
            if !Task.isCancelled { self?.markGaps() }
        }
    }

    // MARK: Leiste

    func zurueck() {
        rueckgaengig.undo()
        nachAuswahl()
        markGaps()
        geaendert?()
    }

    func vor() {
        rueckgaengig.redo()
        nachAuswahl()
        markGaps()
        geaendert?()
    }

    func tastaturZu() {
        flaeche?.resignFirstResponder()
    }

    func merkmal(_ merkmal: Bearbeitung.Merkmal) {
        if auswahl.length == 0, let flaeche {
            flaeche.typingAttributes = Bearbeitung.tippattributeUmschalten(flaeche.typingAttributes, merkmal)
            leisteAuffrischen()
            return
        }
        bearbeiten { text, bereich, _ in Bearbeitung.umschalten(text, bereich, merkmal) }
    }

    func absatzform(_ form: Bearbeitung.Absatzform) {
        bearbeiten { text, bereich, ende in Bearbeitung.absatzformSetzen(text, bereich, form, endform: &ende) }
    }

    func einruecken(_ richtung: Int) {
        bearbeiten { text, bereich, ende in Bearbeitung.einruecken(text, bereich, richtung, endform: &ende) }
    }

    func zitat() {
        bearbeiten { text, bereich, ende in Bearbeitung.zitatUmschalten(text, bereich, endform: &ende) }
    }

    func groesse(_ groesse: FontSize) {
        bearbeiten { text, bereich, ende in Bearbeitung.groesseSetzen(text, bereich, groesse, endform: &ende) }
    }

    func ausrichtung(_ ausrichtung: TextAlign) {
        bearbeiten { text, bereich, ende in Bearbeitung.ausrichtungSetzen(text, bereich, ausrichtung, endform: &ende) }
    }

    func farbe(_ farbe: String?) {
        guard auswahl.length > 0 else {
            if let flaeche {
                var attribute = flaeche.typingAttributes
                attribute[.rmFarbe] = farbe
                let form = attribute[.rmBlock] as? Blockform ?? .standard
                attribute[.foregroundColor] = Abbildung.farbe(farbe) ?? (form.zitat > 0 ? UIColor.secondaryLabel : UIColor.label)
                flaeche.typingAttributes = attribute
            }
            return
        }
        bearbeiten { text, bereich, _ in Bearbeitung.farbeSetzen(text, bereich, farbe) }
    }

    func formatierungEntfernen() {
        bearbeiten { text, bereich, ende in Bearbeitung.formatierungEntfernen(text, bereich, endform: &ende) }
    }

    /// Fragt nach dem Ziel: für die Auswahl, ohne Auswahl für den Link an der Schreibmarke.
    /// As on the desktop the field comes filled in where the selection names an
    /// address itself, or without a selection what was copied.
    func verweisFragen() async {
        let auswahl = auswahl
        if auswahl.length == 0, let (bereich, ziel) = Bearbeitung.verweisBereich(text, auswahl.location) {
            verweisFrage = VerweisFrage(bereich: bereich, ziel: ziel)
        } else {
            let ziel = auswahl.length > 0 ? text.attribute(.rmVerweis, at: auswahl.location, effectiveRange: nil) as? String : nil
            var suggestion: String?
            if ziel == nil {
                let named = auswahl.length > 0 ? text.attributedSubstring(from: auswahl).string : await copiedAddress()
                suggestion = named.flatMap { suggestLink(text: $0) }
            }
            verweisFrage = VerweisFrage(bereich: auswahl, ziel: ziel ?? "", suggestion: suggestion)
        }
    }

    /// Setzt den Link der Frage. Ohne Auswahl wird das Ziel selbst der Text.
    /// `false`: Das Ziel ist keins, das man gefahrlos öffnen kann.
    @discardableResult
    func verweisSetzen(_ frage: VerweisFrage, ziel: String?) -> Bool {
        let ziel = ziel.flatMap { $0.trimmingCharacters(in: .whitespaces).isEmpty ? nil : $0 }
        if let ziel, Bearbeitung.verweisVervollstaendigen(ziel) == nil { return false }
        auswahl = frage.bereich
        if frage.bereich.length == 0, let ziel, let fertig = Bearbeitung.verweisVervollstaendigen(ziel) {
            var attribute = Bearbeitung.tippattribute(text, frage.bereich.location, endform: wirksameEndform)
            attribute[.rmVerweis] = fertig
            attribute[.link] = URL(string: fertig) ?? fertig
            let sichtbar = ziel.hasPrefix("mailto:") ? String(ziel.dropFirst(7)) : ziel
            einsetzen(NSAttributedString(string: sichtbar, attributes: attribute), anpassen: false)
            return true
        }
        bearbeiten { text, bereich, _ in Bearbeitung.verweisSetzen(text, bereich, ziel) }
        return true
    }

    /// The copied text, only if it looks like an address: iOS says so without
    /// asking the person, while reading what another app copied asks each time.
    static func copiedAddress() async -> String? {
        let clipboard = UIPasteboard.general
        guard clipboard.hasStrings,
              let found = try? await clipboard.detectedPatterns(for: [\.probableWebURL, \.links, \.emailAddresses]),
              !found.isEmpty else { return nil }
        return clipboard.string
    }

    // MARK: Bilder und Ablage

    /// Ein vorbereitetes Bild (`bild_vorbereiten`) an der Schreibmarke.
    func bildEinfuegen(_ eingebettet: EmbeddedImage) {
        bilder[eingebettet.image.contentId] = eingebettet.image.content
        neue.append(eingebettet.image)
        var attribute = Bearbeitung.tippattribute(text, auswahl.location, endform: wirksameEndform)
        attribute[.attachment] = Bildanhang(eingebettet.inline, daten: eingebettet.image.content)
        einsetzen(NSAttributedString(string: Abbildung.objektzeichen, attributes: attribute), anpassen: false)
    }

    /// Einfügen aus der Zwischenablage: HTML geht durch den Kern
    /// (bereinigt, `data:`-Bilder werden eigene), ein Bild wird vorbereitet.
    /// `false`: reiner Text — den fügt die Textfläche selbst ein.
    func einfuegenAusAblage() -> Bool {
        let ablage = UIPasteboard.general
        if let html = Self.html(aus: ablage) {
            htmlEinfuegen(html)
            return true
        }
        if let (daten, name) = Self.bild(aus: ablage) {
            do {
                bildEinfuegen(try prepareImage(file: DraftFile(fileName: name, mediaType: nil, content: daten)))
            } catch {
                hinweis = errorText(error)
            }
            return true
        }
        return false
    }

    func htmlEinfuegen(_ html: String) {
        let einfuegung = composeDocumentInsert(html: html)
        for bild in einfuegung.images {
            bilder[bild.contentId] = bild.content
        }
        neue.append(contentsOf: einfuegung.images)
        hinweis = einfuegung.hints.isEmpty ? nil : einfuegung.hints.joined(separator: " ")
        var stueck = einfuegung.document
        // Leere Absätze am Rand trägt ein Einfügen nicht mit.
        while stueck.blocks.count > 1, stueck.blocks.last.map(Self.leer) == true { stueck.blocks.removeLast() }
        while stueck.blocks.count > 1, stueck.blocks.first.map(Self.leer) == true { stueck.blocks.removeFirst() }
        einsetzen(Abbildung.aufbauen(stueck, bilder: bilder), anpassen: true)
    }

    private static func leer(_ block: ComposeBlock) -> Bool {
        if case .preserved = block.kind { return false }
        return block.runs.allSatisfy { $0.text.isEmpty }
    }

    /// Kopieren: HTML aus dem Kern dazu, damit Formatierung im Editor und in
    /// anderen Programmen ankommt; daneben die Textfassung.
    func kopieren() -> Bool {
        let auswahl = auswahl
        guard auswahl.length > 0 else { return false }
        let stueck = Abbildung.lesen(text.attributedSubstring(from: auswahl), endform: nil)
        UIPasteboard.general.setItems([[
            UTType.html.identifier: composeDocumentToHtml(document: stueck),
            UTType.utf8PlainText.identifier: composeDocumentToText(document: stueck),
        ]])
        return true
    }

    private static func html(aus ablage: UIPasteboard) -> String? {
        guard ablage.contains(pasteboardTypes: [UTType.html.identifier]) else { return nil }
        let wert = ablage.value(forPasteboardType: UTType.html.identifier)
        if let text = wert as? String { return text }
        if let daten = wert as? Data { return String(data: daten, encoding: .utf8) }
        return ablage.data(forPasteboardType: UTType.html.identifier).flatMap { String(data: $0, encoding: .utf8) }
    }

    private static func bild(aus ablage: UIPasteboard) -> (Data, String)? {
        guard ablage.hasImages else { return nil }
        for (art, name) in [(UTType.png, T.image + ".png"), (UTType.jpeg, T.image + ".jpg"), (UTType.gif, T.image + ".gif")] {
            if let daten = ablage.data(forPasteboardType: art.identifier) { return (daten, name) }
        }
        return ablage.image.flatMap { Bildvorbereitung.tauglich($0) }.map { ($0, T.image + ".jpg") }
    }

    // MARK: Ändern mit Rückgängig

    private struct Rueckgabe: @unchecked Sendable {
        let bereich: NSRange
        let text: NSAttributedString
        let auswahl: NSRange
        let endform: Blockform?
    }

    /// Wendet `arbeit` auf die Absätze der Auswahl an — auf einer Kopie, die
    /// danach als Ganzes zurückgesetzt wird. So geht jede Änderung an der
    /// Leiste mit einem Schritt rückgängig.
    private func bearbeiten(_ arbeit: (NSMutableAttributedString, NSRange, inout Blockform?) -> Void) {
        let auswahl = auswahl
        let speicher = text
        let absaetze = Abbildung.absaetze(speicher.string as NSString, in: auswahl)
        guard let erster = absaetze.first, let letzter = absaetze.last else { return }
        let schluss = NSMaxRange(Abbildung.mitZeilenende(letzter, speicher.length))
        let ganz = NSRange(location: erster.location, length: schluss - erster.location)
        let kopie = NSMutableAttributedString(attributedString: speicher.attributedSubstring(from: ganz))
        let bisZumEnde = schluss == speicher.length
        var ende: Blockform? = bisZumEnde ? wirksameEndform : nil
        arbeit(kopie, NSRange(location: auswahl.location - ganz.location, length: auswahl.length), &ende)
        ersetzen(ganz, durch: kopie, auswahl: auswahl, endform: bisZumEnde ? ende : endform)
    }

    /// Setzt Text an die Auswahl. `anpassen`: Der erste und der letzte
    /// eingesetzte Absatz übernehmen die Form des Absatzes, in den sie
    /// fallen, wenn sie selbst nur einfacher Text sind — ein eingefügtes Wort
    /// macht aus einem Listenpunkt keinen Absatz.
    private func einsetzen(_ neu: NSAttributedString, anpassen: Bool) {
        let auswahl = auswahl
        let stueck = NSMutableAttributedString(attributedString: neu)
        if anpassen, stueck.length > 0 {
            let hier = Bearbeitung.absaetze(text, NSRange(location: auswahl.location, length: 0), endform: wirksameEndform)[0].form
            let s = stueck.string as NSString
            for absatz in [Abbildung.absaetze(s, in: NSRange(location: 0, length: 0)).first, Abbildung.absaetze(s, in: NSRange(location: s.length, length: 0)).last] {
                guard let absatz else { continue }
                let ganz = Abbildung.mitZeilenende(absatz, s.length)
                if ganz.length > 0, Abbildung.blockform(stueck, ganz.location).isEqual(Blockform.standard) {
                    stueck.addAttribute(.rmBlock, value: hier, range: ganz)
                }
            }
            Abbildung.darstellen(stueck, NSRange(location: 0, length: stueck.length))
        }
        ersetzen(auswahl, durch: stueck, auswahl: NSRange(location: auswahl.location + stueck.length, length: 0), endform: endform)
    }

    private func ersetzen(_ bereich: NSRange, durch neu: NSAttributedString, auswahl nachher: NSRange, endform neueEndform: Blockform?) {
        let speicher = text
        let alt = Rueckgabe(bereich: NSRange(location: bereich.location, length: neu.length), text: speicher.attributedSubstring(from: bereich), auswahl: auswahl, endform: endform)
        if let flaeche, flaeche.markedTextRange != nil { flaeche.unmarkText() }
        speicher.replaceCharacters(in: bereich, with: neu)
        endform = neueEndform
        auswahl = nachher
        let schritte = rueckgaengig
        let selbstGruppieren = !schritte.groupsByEvent && !schritte.isUndoing && !schritte.isRedoing
        if selbstGruppieren { schritte.beginUndoGrouping() }
        schritte.registerUndo(withTarget: self) { steuerung in
            MainActor.assumeIsolated {
                steuerung.ersetzen(alt.bereich, durch: alt.text, auswahl: alt.auswahl, endform: alt.endform)
            }
        }
        if selbstGruppieren { schritte.endUndoGrouping() }
        listenNeuZeichnen(ab: bereich.location)
        nachAuswahl()
        if (neu.string as NSString).range(of: "\u{FFFC}").location != NSNotFound { bewahrtAufnehmen() }
        markGaps()
        geaendert?()
    }

    // MARK: Rückmeldungen der Textfläche (über `Vermittler`)

    /// Die Auswahl hat sich bewegt: Tippattribute und Leiste neu.
    func nachAuswahl() {
        guard let flaeche else { return }
        if flaeche.markedTextRange == nil {
            flaeche.typingAttributes = Bearbeitung.tippattribute(flaeche.textStorage, flaeche.selectedRange.location, endform: wirksameEndform)
        }
        leisteAuffrischen()
    }

    func leisteAuffrischen() {
        guard let leiste, let flaeche else { return }
        let auswahl = flaeche.selectedRange
        var zustand = Werkzeugleiste.Zustand()
        if auswahl.length > 0 {
            zustand.merkmale = Set(Bearbeitung.Merkmal.allCases.filter { Bearbeitung.ueberall(text, auswahl, $0) })
            zustand.verweis = text.attribute(.rmVerweis, at: auswahl.location, effectiveRange: nil) != nil
        } else {
            let z = Abbildung.auszeichnung(flaeche.typingAttributes)
            zustand.merkmale = Set(Bearbeitung.Merkmal.allCases.filter { $0.an(z) })
            zustand.verweis = Bearbeitung.verweisBereich(text, auswahl.location) != nil
        }
        zustand.absatzform = Bearbeitung.absatzform(text, auswahl, endform: wirksameEndform)
        zustand.zitat = Bearbeitung.absaetze(text, auswahl, endform: wirksameEndform).allSatisfy { $0.form.zitat > 0 }
        zustand.kannZurueck = rueckgaengig.canUndo
        zustand.kannVor = rueckgaengig.canRedo
        leiste.zeigen(zustand)
    }

    /// Ein Listenpunkt änderte sich: Die Nummern der folgenden Punkte
    /// zeichnet TextKit sonst erst beim nächsten Rollen neu.
    func listenNeuZeichnen(ab stelle: Int) {
        guard let flaeche, let verwalter = flaeche.textLayoutManager, let inhalt = verwalter.textContentManager else { return }
        let s = flaeche.textStorage.string as NSString
        var ende = min(stelle, s.length)
        var listenpunkte = 0
        // Bis zum Ende der Liste, die hier steht (höchstens 400 Absätze).
        for absatz in Abbildung.absaetze(s, in: NSRange(location: ende, length: s.length - ende)).prefix(400) {
            let form = absatz.length > 0 || absatz.location < s.length ? Abbildung.blockform(flaeche.textStorage, absatz.location) : .standard
            ende = NSMaxRange(absatz)
            if form.listenebene == nil, listenpunkte > 0 || absatz.location > stelle { break }
            if form.listenebene != nil { listenpunkte += 1 }
        }
        guard listenpunkte > 0,
              let anfang = inhalt.location(inhalt.documentRange.location, offsetBy: min(stelle, s.length)),
              let schluss = inhalt.location(inhalt.documentRange.location, offsetBy: ende),
              let bereich = NSTextRange(location: anfang, end: schluss)
        else { return }
        verwalter.invalidateLayout(for: bereich)
    }

    /// Nach jeder Änderung durch Tippen, Einfügen oder Löschen.
    func textGeaendert() {
        geaendert?()
        markGapsLater()
        leisteAuffrischen()
    }

    // MARK: Tippen messen (nur mit `-rm-messen`)

    @ObservationIgnored private var tastendruck: CFTimeInterval?

    func tastendruckBeginnt() {
        if messen { tastendruck = CACurrentMediaTime() }
    }

    func gezeichnet(_ zeitpunkt: CFTimeInterval) {
        guard let anfang = tastendruck else { return }
        tastendruck = nil
        dauern.append((zeitpunkt - anfang) * 1000)
        let sortiert = dauern.sorted()
        let median = sortiert[sortiert.count / 2]
        let p90 = sortiert[min(sortiert.count - 1, Int(Double(sortiert.count) * 0.9))]
        let ueber = sortiert.filter { $0 > 16.7 }.count
        messwerte = String(
            format: "Anschläge %ld, Median %.1f ms, p90 %.1f ms, Max %.1f ms, über 16,7 ms: %ld, Zeichen %ld", // i18n: keep — test readout
            sortiert.count, median, p90, sortiert.last ?? 0, ueber, text.length
        )
    }

    var wartetAufBild: Bool {
        tastendruck != nil
    }
}
