import UIKit
@preconcurrency import RustyMailKern

/// Was die Werkzeugleiste mit dem Text tut — dieselben Regeln wie
/// `schreibdokument::bearbeiten` im Kern (der Desktop rechnet dort), hier auf
/// dem Editortext. Alles arbeitet auf einem `NSMutableAttributedString`, ohne
/// Ansicht: Der Editor gibt einen Ausschnitt hinein und setzt ihn zurück, die
/// Tests prüfen es ohne Bildschirm.
///
/// `endform` ist die Form eines leeren letzten Absatzes, der kein Zeichen hat,
/// das sie tragen könnte (siehe `Abbildung.endform`).
enum Bearbeitung {
    enum Merkmal: CaseIterable, Sendable {
        case fett, kursiv, unterstrichen, durchgestrichen

        func an(_ z: Abbildung.Zeichen) -> Bool {
            switch self {
            case .fett: z.fett
            case .kursiv: z.kursiv
            case .unterstrichen: z.unterstrichen
            case .durchgestrichen: z.durchgestrichen
            }
        }

        var schluessel: NSAttributedString.Key {
            switch self {
            case .fett: .rmFett
            case .kursiv: .rmKursiv
            case .unterstrichen: .underlineStyle
            case .durchgestrichen: .strikethroughStyle
            }
        }

        var wert: Any {
            switch self {
            case .fett, .kursiv: true
            case .unterstrichen, .durchgestrichen: NSUnderlineStyle.single.rawValue
            }
        }
    }

    /// Die Form eines Absatzes für die Knöpfe — ohne Ebene, die bleibt.
    enum Absatzform: Equatable, Sendable {
        case absatz
        case ueberschrift(UInt32)
        case aufzaehlung
        case nummeriert

        init(_ art: Blockart) {
            switch art {
            case .absatz, .bewahrt: self = .absatz
            case let .ueberschrift(stufe): self = .ueberschrift(stufe)
            case .aufzaehlung: self = .aufzaehlung
            case .nummeriert: self = .nummeriert
            }
        }
    }

    // MARK: Zeichen

    /// Hat der ganze Text im Bereich das Merkmal? Bilder zählen nicht.
    static func ueberall(_ text: NSAttributedString, _ bereich: NSRange, _ merkmal: Merkmal) -> Bool {
        var gesehen = false
        var alle = true
        text.enumerateAttributes(in: bereich, options: []) { attribute, stueck, halt in
            guard attribute[.attachment] == nil, !nurZeilenenden(text, stueck) else { return }
            gesehen = true
            if !merkmal.an(Abbildung.auszeichnung(attribute)) {
                alle = false
                halt.pointee = true
            }
        }
        return gesehen && alle
    }

    /// Hat es schon alles, geht es weg, sonst bekommt es alles. Gibt den neuen Zustand zurück.
    @discardableResult
    static func umschalten(_ text: NSMutableAttributedString, _ bereich: NSRange, _ merkmal: Merkmal) -> Bool {
        let wert = !ueberall(text, bereich, merkmal)
        imText(text, bereich, bilder: false) { stueck in
            if wert {
                text.addAttribute(merkmal.schluessel, value: merkmal.wert, range: stueck)
            } else {
                text.removeAttribute(merkmal.schluessel, range: stueck)
            }
        }
        Abbildung.darstellen(text, bereich)
        return wert
    }

    /// Textfarbe; `nil` nimmt sie weg. Nur `#rrggbb` — so schreibt sie der Kern.
    static func farbeSetzen(_ text: NSMutableAttributedString, _ bereich: NSRange, _ farbe: String?) {
        let farbe = farbe.map { $0.lowercased() }.flatMap { Abbildung.farbe($0) == nil ? nil : $0 }
        imText(text, bereich, bilder: false) { stueck in
            if let farbe {
                text.addAttribute(.rmFarbe, value: farbe, range: stueck)
            } else {
                text.removeAttribute(.rmFarbe, range: stueck)
            }
        }
        Abbildung.darstellen(text, bereich)
    }

    /// Verweis im Bereich, auch über Bilder; `nil` nimmt ihn weg. Gibt
    /// `false` zurück, wenn das Ziel niemand gefahrlos öffnen kann.
    @discardableResult
    static func verweisSetzen(_ text: NSMutableAttributedString, _ bereich: NSRange, _ ziel: String?) -> Bool {
        var fertig: String?
        if let ziel {
            guard let gut = verweisVervollstaendigen(ziel) else { return false }
            fertig = gut
        }
        imText(text, bereich, bilder: true) { stueck in
            if let fertig {
                text.addAttribute(.rmVerweis, value: fertig, range: stueck)
            } else {
                text.removeAttribute(.rmVerweis, range: stueck)
            }
        }
        Abbildung.darstellen(text, bereich)
        return true
    }

    /// Die Prüfung des Kerns (`verweis_vervollstaendigen`, dieselbe wie auf
    /// dem Desktop): „www.…“ bekommt https, „name@…“ mailto; andere Schemata
    /// (javascript:, data:, file:) nie.
    static func verweisVervollstaendigen(_ eingabe: String) -> String? {
        RustyMailKern.verweisVervollstaendigen(ziel: eingabe)
    }

    /// Alle Auszeichnung weg — Verweise und Bilder bleiben. Überschriften
    /// werden Absätze, Größe und Ausrichtung normal. Listen und Zitate
    /// bleiben: Sie sind Gliederung, keine Formatierung.
    static func formatierungEntfernen(_ text: NSMutableAttributedString, _ bereich: NSRange, endform: inout Blockform?) {
        imText(text, bereich, bilder: false) { stueck in
            for schluessel in [NSAttributedString.Key.rmFett, .rmKursiv, .underlineStyle, .strikethroughStyle, .rmFarbe] {
                text.removeAttribute(schluessel, range: stueck)
            }
        }
        formenAendern(text, bereich, endform: &endform) { form, bewahrt in
            let art: Blockart = form.istUeberschrift ? .absatz : form.art
            return bewahrt ? form.mit(art: art) : form.mit(art: art, groesse: .normal, ausrichtung: .links)
        }
    }

    // MARK: Absätze

    struct Absatz {
        /// Samt `\n`; Länge 0 beim leeren letzten Absatz.
        let bereich: NSRange
        let form: Blockform
        let bewahrt: Bool
    }

    static func absaetze(_ text: NSAttributedString, _ bereich: NSRange, endform: Blockform?) -> [Absatz] {
        let s = text.string as NSString
        return Abbildung.absaetze(s, in: bereich).map { absatz in
            let ganz = Abbildung.mitZeilenende(absatz, s.length)
            if ganz.length == 0 {
                let form = endform ?? (absatz.location > 0 ? Abbildung.blockform(text, absatz.location - 1) : .standard)
                return Absatz(bereich: ganz, form: form, bewahrt: false)
            }
            let bewahrt = absatz.length > 0 && text.attribute(.attachment, at: absatz.location, effectiveRange: nil) is BewahrtAnhang
            return Absatz(bereich: ganz, form: Abbildung.blockform(text, ganz.location), bewahrt: bewahrt)
        }
    }

    /// Welche Form die Absätze im Bereich gemeinsam haben, falls eine.
    static func absatzform(_ text: NSAttributedString, _ bereich: NSRange, endform: Blockform?) -> Absatzform? {
        let formen = absaetze(text, bereich, endform: endform).filter { !$0.bewahrt }.map { Absatzform($0.form.art) }
        guard let erste = formen.first, formen.allSatisfy({ $0 == erste }) else { return nil }
        return erste
    }

    /// Setzt die Form. Eine Liste, die schon alle sind, wird wieder Absatz —
    /// derselbe Knopf schaltet an und aus.
    static func absatzformSetzen(_ text: NSMutableAttributedString, _ bereich: NSRange, _ ziel: Absatzform, endform: inout Blockform?) {
        let schon = absatzform(text, bereich, endform: endform) == ziel
        formenAendern(text, bereich, endform: &endform) { form, bewahrt in
            guard !bewahrt else { return form }
            let ebene = form.listenebene ?? 0
            let art: Blockart = switch ziel {
            case .aufzaehlung where schon, .nummeriert where schon, .absatz: .absatz
            case let .ueberschrift(stufe): .ueberschrift(stufe: min(max(stufe, 1), 3))
            case .aufzaehlung: .aufzaehlung(ebene: ebene)
            case .nummeriert: .nummeriert(ebene: ebene)
            }
            return form.mit(art: art)
        }
    }

    static let listenebeneHoechstens: UInt32 = 5
    static let zitatebeneHoechstens: UInt32 = 16

    /// Listenpunkte ein (`+1`) oder aus (`-1`); auf Ebene 0 ausgerückt wird
    /// ein Absatz daraus. Gibt zurück, ob sich etwas änderte.
    @discardableResult
    static func einruecken(_ text: NSMutableAttributedString, _ bereich: NSRange, _ richtung: Int, endform: inout Blockform?) -> Bool {
        var geaendert = false
        formenAendern(text, bereich, endform: &endform) { form, _ in
            let neu: Blockart
            switch (form.art, richtung > 0) {
            case let (.aufzaehlung(ebene), true): neu = .aufzaehlung(ebene: min(ebene + 1, listenebeneHoechstens))
            case let (.nummeriert(ebene), true): neu = .nummeriert(ebene: min(ebene + 1, listenebeneHoechstens))
            case (.aufzaehlung(0), false), (.nummeriert(0), false): neu = .absatz
            case let (.aufzaehlung(ebene), false): neu = .aufzaehlung(ebene: ebene - 1)
            case let (.nummeriert(ebene), false): neu = .nummeriert(ebene: ebene - 1)
            default: return form
            }
            if neu != form.art { geaendert = true }
            return form.mit(art: neu)
        }
        return geaendert
    }

    /// Sind alle zitiert, eine Ebene weniger, sonst eine mehr.
    static func zitatUmschalten(_ text: NSMutableAttributedString, _ bereich: NSRange, endform: inout Blockform?) {
        let alle = absaetze(text, bereich, endform: endform).allSatisfy { $0.form.zitat > 0 }
        formenAendern(text, bereich, endform: &endform) { form, _ in
            form.mit(zitat: alle ? form.zitat - 1 : min(form.zitat + 1, zitatebeneHoechstens))
        }
    }

    static func groesseSetzen(_ text: NSMutableAttributedString, _ bereich: NSRange, _ groesse: Schriftgroesse, endform: inout Blockform?) {
        formenAendern(text, bereich, endform: &endform) { form, bewahrt in
            bewahrt ? form : form.mit(groesse: groesse)
        }
    }

    static func ausrichtungSetzen(_ text: NSMutableAttributedString, _ bereich: NSRange, _ ausrichtung: Ausrichtung, endform: inout Blockform?) {
        formenAendern(text, bereich, endform: &endform) { form, bewahrt in
            bewahrt ? form : form.mit(ausrichtung: ausrichtung)
        }
    }

    // MARK: Tippen

    /// Womit an der Stelle getippt wird: wie das Zeichen davor (am Anfang
    /// eines Absatzes wie das erste), aber ohne Verweis, wenn er hier endet —
    /// wer hinter einem Link weiterschreibt, will ihn nicht verlängern. Dazu
    /// die Form des Absatzes und ihre Darstellung.
    static func tippattribute(_ text: NSAttributedString, _ stelle: Int, endform: Blockform?) -> [NSAttributedString.Key: Any] {
        let s = text.string as NSString
        let absatz = Abbildung.absaetze(s, in: NSRange(location: min(stelle, s.length), length: 0))[0]
        let form = absaetze(text, NSRange(location: absatz.location, length: 0), endform: endform)[0].form
        var z = Abbildung.Zeichen()
        if absatz.length > 0 {
            let quelle = stelle > absatz.location ? stelle - 1 : absatz.location
            var attribute = text.attributes(at: quelle, effectiveRange: nil)
            if attribute[.attachment] != nil, stelle < NSMaxRange(absatz) {
                attribute = text.attributes(at: min(stelle, NSMaxRange(absatz) - 1), effectiveRange: nil)
            }
            z = Abbildung.auszeichnung(attribute)
            if let verweis = z.verweis {
                let danach = stelle < NSMaxRange(absatz) ? text.attribute(.rmVerweis, at: stelle, effectiveRange: nil) as? String : nil
                if stelle == absatz.location || danach != verweis { z.verweis = nil }
            }
        }
        var aus: [NSAttributedString.Key: Any] = [
            .rmBlock: form,
            .paragraphStyle: Abbildung.absatzstil(form),
            .font: Abbildung.schrift(form, fett: z.fett, kursiv: z.kursiv),
            .foregroundColor: Abbildung.farbe(z.farbe) ?? (form.zitat > 0 ? UIColor.secondaryLabel : UIColor.label),
        ]
        if z.fett { aus[.rmFett] = true }
        if z.kursiv { aus[.rmKursiv] = true }
        if z.unterstrichen { aus[.underlineStyle] = NSUnderlineStyle.single.rawValue }
        if z.durchgestrichen { aus[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
        if let farbe = z.farbe { aus[.rmFarbe] = farbe }
        if let verweis = z.verweis {
            aus[.rmVerweis] = verweis
            aus[.link] = URL(string: verweis) ?? verweis
        }
        return aus
    }

    /// Schaltet ein Merkmal in den Tippattributen (Auswahl ohne Länge).
    static func tippattributeUmschalten(_ attribute: [NSAttributedString.Key: Any], _ merkmal: Merkmal) -> [NSAttributedString.Key: Any] {
        var aus = attribute
        if merkmal.an(Abbildung.auszeichnung(attribute)) {
            aus[merkmal.schluessel] = nil
        } else {
            aus[merkmal.schluessel] = merkmal.wert
        }
        let z = Abbildung.auszeichnung(aus)
        let form = aus[.rmBlock] as? Blockform ?? .standard
        aus[.font] = Abbildung.schrift(form, fett: z.fett, kursiv: z.kursiv)
        return aus
    }

    /// Der ganze Verweis an der Stelle (oder der direkt davor endet) — für
    /// „Link bearbeiten“ ohne Auswahl.
    static func verweisBereich(_ text: NSAttributedString, _ stelle: Int) -> (NSRange, String)? {
        for kandidat in [stelle, stelle - 1] where kandidat >= 0 && kandidat < text.length {
            var bereich = NSRange()
            if let ziel = text.attribute(.rmVerweis, at: kandidat, longestEffectiveRange: &bereich, in: NSRange(location: 0, length: text.length)) as? String {
                return (bereich, ziel)
            }
        }
        return nil
    }

    // MARK: Helfer

    /// Ruft `f` für die Textstücke im Bereich, ohne Zeilenenden — ein `\n`
    /// trägt keine Auszeichnung. Bilder nur mit `bilder`.
    private static func imText(_ text: NSMutableAttributedString, _ bereich: NSRange, bilder: Bool, _ f: (NSRange) -> Void) {
        var stuecke: [NSRange] = []
        text.enumerateAttribute(.attachment, in: bereich, options: []) { anhang, stueck, _ in
            if anhang is BewahrtAnhang { return }
            if anhang != nil, !bilder { return }
            stuecke.append(contentsOf: ohneZeilenenden(text, stueck))
        }
        stuecke.forEach(f)
    }

    private static func ohneZeilenenden(_ text: NSAttributedString, _ bereich: NSRange) -> [NSRange] {
        let s = text.string as NSString
        var aus: [NSRange] = []
        var anfang = bereich.location
        while anfang < NSMaxRange(bereich) {
            let zeile = s.range(of: "\n", options: .literal, range: NSRange(location: anfang, length: NSMaxRange(bereich) - anfang))
            let ende = zeile.location == NSNotFound ? NSMaxRange(bereich) : zeile.location
            if ende > anfang { aus.append(NSRange(location: anfang, length: ende - anfang)) }
            anfang = ende + 1
        }
        return aus
    }

    private static func nurZeilenenden(_ text: NSAttributedString, _ bereich: NSRange) -> Bool {
        ohneZeilenenden(text, bereich).isEmpty
    }

    /// Ändert die Form jedes Absatzes im Bereich und stellt sie dar.
    private static func formenAendern(
        _ text: NSMutableAttributedString,
        _ bereich: NSRange,
        endform: inout Blockform?,
        _ aenderung: (Blockform, Bool) -> Blockform
    ) {
        for absatz in absaetze(text, bereich, endform: endform) {
            let neu = aenderung(absatz.form, absatz.bewahrt)
            if absatz.bereich.length == 0 {
                endform = neu
            } else if !neu.isEqual(absatz.form) {
                text.addAttribute(.rmBlock, value: neu, range: absatz.bereich)
            }
        }
        Abbildung.darstellen(text, bereich)
    }
}
