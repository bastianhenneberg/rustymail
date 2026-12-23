import UIKit
@preconcurrency import RustyMailKern

/// Dokument → Editortext → Dokument. Ohne Verlust: Was `aufbauen` aus einem
/// Dokument macht, gibt `lesen` gleich zurück (Test: `EditorTests`).
///
/// Ein Block ist ein Absatz, getrennt durch `\n`. Ein Zeilenumbruch in einem
/// Block (`\n` im Lauf) steht als U+2028 — der bricht die Zeile, ohne einen
/// Absatz zu beginnen. Ein Bild ist U+FFFC mit `Bildanhang`, ein bewahrter
/// Block ein eigener Absatz aus U+FFFC mit `BewahrtAnhang`.
enum Abbildung {
    static let zeilenumbruch = "\u{2028}"
    static let objektzeichen = "\u{FFFC}"

    // MARK: Dokument → Text

    static func aufbauen(_ dokument: ComposeDocument, bilder: [String: Data]) -> NSMutableAttributedString {
        let aus = NSMutableAttributedString()
        let bloecke = dokument.blocks.isEmpty ? [leererBlock] : dokument.blocks
        for (nummer, block) in bloecke.enumerated() {
            let form = Blockform(block)
            if case let .preserved(html) = block.kind {
                aus.append(NSAttributedString(
                    string: objektzeichen,
                    attributes: [.attachment: BewahrtAnhang(html: html, bilder: bilder), .rmBlock: form]
                ))
            } else {
                for lauf in block.runs where !lauf.text.isEmpty {
                    var attribute = wahrheit(lauf)
                    attribute[.rmBlock] = form
                    if let bild = lauf.image {
                        attribute[.attachment] = Bildanhang(bild, daten: bilder[bild.contentId])
                        aus.append(NSAttributedString(string: objektzeichen, attributes: attribute))
                    } else {
                        let text = lauf.text.replacingOccurrences(of: "\r", with: "")
                            .replacingOccurrences(of: "\n", with: zeilenumbruch)
                        aus.append(NSAttributedString(string: text, attributes: attribute))
                    }
                }
            }
            if nummer < bloecke.count - 1 {
                aus.append(NSAttributedString(string: "\n", attributes: [.rmBlock: form]))
            }
        }
        darstellen(aus, NSRange(location: 0, length: aus.length))
        return aus
    }

    /// Die Form des letzten Blocks. Ist er leer, hat er kein Zeichen, das sie
    /// tragen könnte — der Editor hält sie dann selbst.
    static func endform(_ dokument: ComposeDocument) -> Blockform {
        dokument.blocks.last.map(Blockform.init) ?? .standard
    }

    static var leererBlock: ComposeBlock {
        ComposeBlock(kind: .paragraph, quote: 0, size: .normal, align: .left, runs: [])
    }

    /// Die Attribute, die einen Lauf ausmachen (ohne Bild).
    static func wahrheit(_ lauf: Run) -> [NSAttributedString.Key: Any] {
        var attribute: [NSAttributedString.Key: Any] = [:]
        if lauf.bold { attribute[.rmFett] = true }
        if lauf.italic { attribute[.rmKursiv] = true }
        if lauf.underline { attribute[.underlineStyle] = NSUnderlineStyle.single.rawValue }
        if lauf.strikethrough { attribute[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
        if let farbe = lauf.color { attribute[.rmFarbe] = farbe }
        if let verweis = lauf.link { attribute[.rmVerweis] = verweis }
        return attribute
    }

    // MARK: Text → Dokument

    /// `endform`: die Form eines leeren letzten Absatzes (siehe `endform(_:)`);
    /// `nil` nimmt die des Absatzes davor, wie ein neuer Absatz sie erbt.
    static func lesen(_ text: NSAttributedString, endform: Blockform? = nil) -> ComposeDocument {
        let s = text.string as NSString
        var bloecke: [ComposeBlock] = []
        for absatz in alleAbsaetze(s) {
            let form: Blockform
            if absatz.length > 0 {
                form = blockform(text, absatz.location)
            } else if absatz.location < s.length {
                form = blockform(text, absatz.location)
            } else {
                form = endform ?? (absatz.location > 0 ? blockform(text, absatz.location - 1) : .standard)
            }
            bloecke.append(contentsOf: lesenAbsatz(text, absatz, form))
        }
        return ComposeDocument(blocks: bloecke.isEmpty ? [leererBlock] : bloecke)
    }

    static func blockform(_ text: NSAttributedString, _ stelle: Int) -> Blockform {
        guard stelle < text.length else { return .standard }
        return text.attribute(.rmBlock, at: stelle, effectiveRange: nil) as? Blockform ?? .standard
    }

    /// Meist ein Block. Steht neben einem bewahrten Block noch Text (er kam
    /// über die Zwischenablage hinein), wird der Text ein eigener Absatz —
    /// der bewahrte Block bleibt, wie er war.
    private static func lesenAbsatz(_ text: NSAttributedString, _ absatz: NSRange, _ form: Blockform) -> [ComposeBlock] {
        var bloecke: [ComposeBlock] = []
        var laeufe: [Run] = []
        func block(_ art: BlockKind, _ laeufe: [Run]) -> ComposeBlock {
            ComposeBlock(kind: art, quote: form.zitat, size: form.groesse, align: form.ausrichtung, runs: geordnet(laeufe))
        }
        text.enumerateAttributes(in: absatz, options: []) { attribute, bereich, _ in
            if let bewahrt = attribute[.attachment] as? BewahrtAnhang {
                if !geordnet(laeufe).isEmpty { bloecke.append(block(.paragraph, laeufe)) }
                laeufe = []
                bloecke.append(block(.preserved(html: bewahrt.html), []))
                return
            }
            let z = auszeichnung(attribute)
            if let bild = attribute[.attachment] as? Bildanhang {
                for _ in 0..<bereich.length {
                    laeufe.append(lauf(objektzeichen, z, bild: bild.inlinebild))
                }
                return
            }
            let stueck = (text.string as NSString).substring(with: bereich)
                .replacingOccurrences(of: objektzeichen, with: "")
                .replacingOccurrences(of: "\r", with: "")
                .replacingOccurrences(of: zeilenumbruch, with: "\n")
            laeufe.append(lauf(stueck, z, bild: nil))
        }
        let rest = geordnet(laeufe)
        if bloecke.isEmpty || !rest.isEmpty {
            bloecke.append(block(form.art, rest))
        }
        return bloecke
    }

    struct Zeichen: Equatable {
        var fett = false
        var kursiv = false
        var unterstrichen = false
        var durchgestrichen = false
        var farbe: String?
        var verweis: String?
    }

    static func auszeichnung(_ attribute: [NSAttributedString.Key: Any]) -> Zeichen {
        Zeichen(
            fett: (attribute[.rmFett] as? Bool) == true,
            kursiv: (attribute[.rmKursiv] as? Bool) == true,
            unterstrichen: ((attribute[.underlineStyle] as? Int) ?? 0) != 0,
            durchgestrichen: ((attribute[.strikethroughStyle] as? Int) ?? 0) != 0,
            farbe: attribute[.rmFarbe] as? String,
            verweis: attribute[.rmVerweis] as? String
        )
    }

    private static func lauf(_ text: String, _ z: Zeichen, bild: InlineImage?) -> Run {
        Run(
            text: text, bold: z.fett, italic: z.kursiv, underline: z.unterstrichen,
            strikethrough: z.durchgestrichen, color: z.farbe, link: z.verweis, image: bild
        )
    }

    /// Wie `Schreibblock::ordnen` im Kern: gleich ausgezeichnete Nachbarn
    /// zusammen, leere Läufe weg, Bilder immer einzeln.
    static func geordnet(_ laeufe: [Run]) -> [Run] {
        var aus: [Run] = []
        for lauf in laeufe where !lauf.text.isEmpty {
            if let letzter = aus.last, letzter.image == nil, lauf.image == nil,
               letzter.bold == lauf.bold, letzter.italic == lauf.italic,
               letzter.underline == lauf.underline, letzter.strikethrough == lauf.strikethrough,
               letzter.color == lauf.color, letzter.link == lauf.link {
                aus[aus.count - 1].text += lauf.text
            } else {
                aus.append(lauf)
            }
        }
        return aus
    }

    // MARK: Absätze

    /// Die Absätze (ohne ihr `\n`), die `bereich` berührt. Endet eine Auswahl
    /// direkt hinter einem `\n`, zählt der nächste Absatz nicht mit — so wählt
    /// ein dreifaches Tippen einen Absatz, nicht zwei.
    static func absaetze(_ s: NSString, in bereich: NSRange) -> [NSRange] {
        let stelle = min(bereich.location, s.length)
        let davor = s.range(of: "\n", options: [.literal, .backwards], range: NSRange(location: 0, length: stelle))
        var anfang = davor.location == NSNotFound ? 0 : davor.location + 1
        let schluss = NSMaxRange(bereich) - (bereich.length > 0 ? 1 : 0)
        var aus: [NSRange] = []
        while true {
            let zeile = s.range(of: "\n", options: .literal, range: NSRange(location: anfang, length: s.length - anfang))
            let ende = zeile.location == NSNotFound ? s.length : zeile.location
            aus.append(NSRange(location: anfang, length: ende - anfang))
            if zeile.location == NSNotFound || ende >= schluss { break }
            anfang = ende + 1
        }
        return aus
    }

    /// Alle Absätze, auch der leere hinter einem `\n` am Schluss.
    static func alleAbsaetze(_ s: NSString) -> [NSRange] {
        var aus = absaetze(s, in: NSRange(location: 0, length: s.length))
        if s.length > 0, s.hasSuffix("\n"), let letzter = aus.last, NSMaxRange(letzter) < s.length {
            aus.append(NSRange(location: s.length, length: 0))
        }
        return aus
    }

    /// Ein Absatz samt seinem `\n`, falls er eins hat.
    static func mitZeilenende(_ absatz: NSRange, _ laenge: Int) -> NSRange {
        NSRange(location: absatz.location, length: min(absatz.length + 1, laenge - absatz.location))
    }

    /// Where every block of `lesen` stands: usually a paragraph; next to a kept
    /// block the text is a block of its own (as in `lesenAbsatz`).
    static func blockRanges(_ text: NSAttributedString) -> [NSRange] {
        alleAbsaetze(text.string as NSString).flatMap { absatz -> [NSRange] in
            var ranges: [NSRange] = []
            var start = absatz.location
            text.enumerateAttribute(.attachment, in: absatz) { value, range, _ in
                guard value is BewahrtAnhang else { return }
                if range.location > start { ranges.append(NSRange(location: start, length: range.location - start)) }
                ranges.append(range)
                start = NSMaxRange(range)
            }
            if ranges.isEmpty || start < NSMaxRange(absatz) {
                ranges.append(NSRange(location: start, length: NSMaxRange(absatz) - start))
            }
            return ranges
        }
    }

    // MARK: Darstellung

    /// Leitet Schrift, Farbe, Einzug und Verweis-Darstellung aus den eigenen
    /// Attributen ab, für alle Absätze, die `bereich` berührt. Jeder Absatz
    /// bekommt dabei durchgehend die Form seines ersten Zeichens: Wer zwei
    /// Absätze zusammenlöscht, behält die Form des oberen.
    static func darstellen(_ text: NSMutableAttributedString, _ bereich: NSRange) {
        let s = text.string as NSString
        guard s.length > 0 else { return }
        for absatz in absaetze(s, in: bereich) {
            let ganz = mitZeilenende(absatz, s.length)
            guard ganz.length > 0 else { continue }
            let form = blockform(text, ganz.location)
            var gleich = NSRange()
            if text.attribute(.rmBlock, at: ganz.location, longestEffectiveRange: &gleich, in: ganz) == nil || gleich != ganz {
                text.addAttribute(.rmBlock, value: form, range: ganz)
            }
            text.addAttribute(.paragraphStyle, value: absatzstil(form), range: ganz)
            text.enumerateAttributes(in: ganz, options: []) { attribute, lauf, _ in
                let z = auszeichnung(attribute)
                var neu: [NSAttributedString.Key: Any] = [
                    .font: schrift(form, fett: z.fett, kursiv: z.kursiv),
                    .foregroundColor: farbe(z.farbe) ?? (form.zitat > 0 ? UIColor.secondaryLabel : UIColor.label),
                ]
                if let verweis = z.verweis {
                    neu[.link] = URL(string: verweis) ?? verweis
                }
                text.addAttributes(neu, range: lauf)
                if z.verweis == nil, attribute[.link] != nil {
                    text.removeAttribute(.link, range: lauf)
                }
            }
        }
    }

    /// Einzug je Zitatebene und je Listenebene. Der Platz links bleibt frei
    /// für Zitatstrich und Aufzählungszeichen (`Absatzfragment`).
    static let zitatEinzug: CGFloat = 14
    static let listenEinzug: CGFloat = 24

    static func einzug(_ form: Blockform) -> CGFloat {
        CGFloat(form.zitat) * zitatEinzug + (form.listenebene.map { CGFloat($0 + 1) * listenEinzug } ?? 0)
    }

    nonisolated(unsafe) private static var stile: [Blockform: NSParagraphStyle] = [:]
    nonisolated(unsafe) private static var schriften: [String: UIFont] = [:]

    static func absatzstil(_ form: Blockform) -> NSParagraphStyle {
        if let stil = stile[form] { return stil }
        let stil = NSMutableParagraphStyle()
        let links = einzug(form)
        stil.firstLineHeadIndent = links
        stil.headIndent = links
        stil.alignment = switch form.ausrichtung {
        case .left: .natural
        case .center: .center
        case .right: .right
        }
        if form.istUeberschrift {
            stil.paragraphSpacingBefore = 6
            stil.paragraphSpacing = 2
        }
        stile[form] = stil
        return stil
    }

    static func schriftgroesse(_ form: Blockform) -> CGFloat {
        if case let .heading(stufe) = form.art {
            return switch stufe {
            case ...1: 26
            case 2: 22
            default: 19
            }
        }
        return switch form.groesse {
        case .small: 14
        case .normal: 17
        case .large: 21
        }
    }

    static func schrift(_ form: Blockform, fett: Bool, kursiv: Bool) -> UIFont {
        let groesse = schriftgroesse(form)
        let dick = fett || form.istUeberschrift
        let schluessel = "\(groesse)-\(dick)-\(kursiv)"
        if let schrift = schriften[schluessel] { return schrift }
        var schrift = UIFont.systemFont(ofSize: groesse, weight: dick ? .bold : .regular)
        if kursiv, let schraeg = schrift.fontDescriptor.withSymbolicTraits(schrift.fontDescriptor.symbolicTraits.union(.traitItalic)) {
            schrift = UIFont(descriptor: schraeg, size: groesse)
        }
        schriften[schluessel] = schrift
        return schrift
    }

    /// `#rrggbb` → Farbe.
    static func farbe(_ text: String?) -> UIColor? {
        guard let text, text.count == 7, text.hasPrefix("#"), let wert = UInt32(text.dropFirst(), radix: 16) else { return nil }
        return UIColor(
            red: CGFloat((wert >> 16) & 0xFF) / 255,
            green: CGFloat((wert >> 8) & 0xFF) / 255,
            blue: CGFloat(wert & 0xFF) / 255,
            alpha: 1
        )
    }
}
