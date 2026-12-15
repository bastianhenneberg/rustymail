import UIKit
@preconcurrency import RustyMailKern

// Der Editor schreibt in einen `NSTextStorage`, aber die Wahrheit ist das
// `Schreibdokument` des Kerns (#11456). Damit der Weg Dokument → Editor →
// Dokument nichts verliert, trägt der Text eigene Attribute, die genau die
// Felder des Kerns halten. Schrift, Farbe, Einzug und Verweis-Darstellung
// werden daraus abgeleitet (`Abbildung.darstellen`) — nie umgekehrt.

extension NSAttributedString.Key {
    /// Die Form des Absatzes (`Blockform`), über den ganzen Absatz samt Zeilenende.
    static let rmBlock = NSAttributedString.Key("rustymail.block")
    /// `Lauf.fett`. Eigenes Attribut, weil eine Überschrift auch ohne Fett fett aussieht.
    static let rmFett = NSAttributedString.Key("rustymail.fett")
    static let rmKursiv = NSAttributedString.Key("rustymail.kursiv")
    /// `Lauf.farbe`, wie der Kern sie schreibt (`#rrggbb`).
    static let rmFarbe = NSAttributedString.Key("rustymail.farbe")
    /// `Lauf.verweis`. `.link` ist nur die Darstellung.
    static let rmVerweis = NSAttributedString.Key("rustymail.verweis")
}

/// Die Form eines Absatzes: alles am `Schreibblock` ausser den Läufen. Ein
/// bewahrter Block hat hier `art == .absatz`; was ihn bewahrt macht, ist sein
/// Anhang (`BewahrtAnhang`).
///
/// Eine Klasse, weil `NSAttributedString` gleiche Werte über `isEqual`
/// zusammenfasst — ein Swift-Wert käme verpackt an und wäre nie gleich.
final class Blockform: NSObject, @unchecked Sendable {
    let art: Blockart
    let zitat: UInt32
    let groesse: Schriftgroesse
    let ausrichtung: Ausrichtung

    init(art: Blockart = .absatz, zitat: UInt32 = 0, groesse: Schriftgroesse = .normal, ausrichtung: Ausrichtung = .links) {
        if case .bewahrt = art {
            self.art = .absatz
        } else {
            self.art = art
        }
        self.zitat = zitat
        self.groesse = groesse
        self.ausrichtung = ausrichtung
    }

    convenience init(_ block: Schreibblock) {
        self.init(art: block.art, zitat: block.zitat, groesse: block.groesse, ausrichtung: block.ausrichtung)
    }

    static let standard = Blockform()

    func mit(art: Blockart? = nil, zitat: UInt32? = nil, groesse: Schriftgroesse? = nil, ausrichtung: Ausrichtung? = nil) -> Blockform {
        Blockform(art: art ?? self.art, zitat: zitat ?? self.zitat, groesse: groesse ?? self.groesse, ausrichtung: ausrichtung ?? self.ausrichtung)
    }

    var listenebene: UInt32? {
        switch art {
        case let .aufzaehlung(ebene), let .nummeriert(ebene): ebene
        default: nil
        }
    }

    var istUeberschrift: Bool {
        if case .ueberschrift = art { return true }
        return false
    }

    var istNummeriert: Bool {
        if case .nummeriert = art { return true }
        return false
    }

    override func isEqual(_ object: Any?) -> Bool {
        guard let andere = object as? Blockform else { return false }
        return art == andere.art && zitat == andere.zitat && groesse == andere.groesse && ausrichtung == andere.ausrichtung
    }

    override var hash: Int {
        var h = Hasher()
        h.combine(artKennung)
        h.combine(zitat)
        h.combine(groesseKennung)
        h.combine(ausrichtungKennung)
        return h.finalize()
    }

    private var artKennung: Int {
        switch art {
        case .absatz: 0
        case let .ueberschrift(stufe): 10 + Int(stufe)
        case let .aufzaehlung(ebene): 20 + Int(ebene)
        case let .nummeriert(ebene): 40 + Int(ebene)
        case .bewahrt: 60
        }
    }

    private var groesseKennung: Int {
        switch groesse {
        case .klein: 0
        case .normal: 1
        case .gross: 2
        }
    }

    private var ausrichtungKennung: Int {
        switch ausrichtung {
        case .links: 0
        case .mitte: 1
        case .rechts: 2
        }
    }

    override var description: String {
        "Blockform(\(art), zitat \(zitat), \(groesse), \(ausrichtung))"
    }
}

/// Ein Bild im Text. Das Zeichen U+FFFC trägt es — dasselbe, das der Kern
/// für ein Bild zählt.
final class Bildanhang: NSTextAttachment {
    let inlinebild: Inlinebild

    init(_ inlinebild: Inlinebild, daten: Data?) {
        self.inlinebild = inlinebild
        super.init(data: nil, ofType: nil)
        image = daten.flatMap(UIImage.init(data:)) ?? Self.platzhalter(inlinebild)
        bounds = CGRect(x: 0, y: 0, width: CGFloat(max(inlinebild.breite, 1)), height: CGFloat(max(inlinebild.hoehe, 1)))
    }

    required init?(coder: NSCoder) {
        nil
    }

    /// Nie breiter als die Zeile: Ein Foto mit 600 Pixeln passt nicht auf ein Telefon.
    override func attachmentBounds(
        for attributes: [NSAttributedString.Key: Any],
        location: any NSTextLocation,
        textContainer: NSTextContainer?,
        proposedLineFragment: CGRect,
        position: CGPoint
    ) -> CGRect {
        Self.eingepasst(bounds.size, breite: proposedLineFragment.width)
    }

    override func attachmentBounds(
        for textContainer: NSTextContainer?,
        proposedLineFragment lineFrag: CGRect,
        glyphPosition position: CGPoint,
        characterIndex charIndex: Int
    ) -> CGRect {
        Self.eingepasst(bounds.size, breite: lineFrag.width)
    }

    static func eingepasst(_ groesse: CGSize, breite: CGFloat) -> CGRect {
        let platz = max(breite - 8, 40)
        guard groesse.width > platz else { return CGRect(origin: .zero, size: groesse) }
        let faktor = platz / groesse.width
        return CGRect(x: 0, y: 0, width: platz, height: (groesse.height * faktor).rounded())
    }

    /// Ein Bild ohne Bytes (Entwurf von einem anderen Gerät, dessen Bild
    /// nicht mitkam): eine graue Fläche in seiner Größe, mit dem Alt-Text.
    private static func platzhalter(_ bild: Inlinebild) -> UIImage {
        let groesse = CGSize(width: CGFloat(max(min(bild.breite, 600), 24)), height: CGFloat(max(min(bild.hoehe, 600), 24)))
        return UIGraphicsImageRenderer(size: groesse).image { ctx in
            UIColor.secondarySystemFill.setFill()
            ctx.fill(CGRect(origin: .zero, size: groesse))
            let text = bild.alt as NSString
            text.draw(
                in: CGRect(x: 4, y: 4, width: groesse.width - 8, height: groesse.height - 8),
                withAttributes: [.font: UIFont.preferredFont(forTextStyle: .caption1), .foregroundColor: UIColor.secondaryLabel]
            )
        }
    }
}
