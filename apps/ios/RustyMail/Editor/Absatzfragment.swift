import UIKit

/// Zeichnet, was links neben einem Absatz steht: Zitatstriche je Ebene und
/// das Zeichen eines Listenpunkts („•“ oder „3.“). Der Platz dafür ist der
/// Einzug aus `Abbildung.absatzstil`; im Text steht davon nichts — das
/// Zeichen gehört zur Form, nicht zum Inhalt.
final class Absatzfragment: NSTextLayoutFragment {
    private var form: Blockform {
        guard let absatz = textElement as? NSTextParagraph, absatz.attributedString.length > 0 else { return .standard }
        return absatz.attributedString.attribute(.rmBlock, at: 0, effectiveRange: nil) as? Blockform ?? .standard
    }

    /// Bis an den linken Rand des Containers: Ein eingerücktes Fragment
    /// beginnt erst am Einzug, und was links davon gezeichnet wird — die
    /// Nummer „12.“ —, schnitte die Fläche sonst ab.
    override var renderingSurfaceBounds: CGRect {
        let rahmen = layoutFragmentFrame
        return super.renderingSurfaceBounds.union(CGRect(x: -rahmen.minX, y: 0, width: max(rahmen.maxX, 1), height: rahmen.height))
    }

    override func draw(at point: CGPoint, in context: CGContext) {
        super.draw(at: point, in: context)
        let form = form
        guard form.zitat > 0 || form.listenebene != nil else { return }
        UIGraphicsPushContext(context)
        defer { UIGraphicsPopContext() }
        // Das Fragment beginnt am linken Rand des Containers; der Einzug liegt darin.
        let links = point.x - layoutFragmentFrame.minX + (textLayoutManager?.textContainer?.lineFragmentPadding ?? 0)
        if form.zitat > 0 {
            UIColor.tintColor.withAlphaComponent(0.55).setFill()
            for ebene in 0..<Int(min(form.zitat, 16)) {
                let x = links + CGFloat(ebene) * Abbildung.zitatEinzug + 2
                context.fill(CGRect(x: x, y: point.y, width: 2.5, height: layoutFragmentFrame.height))
            }
        }
        guard let ebene = form.listenebene, let zeile = textLineFragments.first else { return }
        let schrift = Abbildung.schrift(form, fett: false, kursiv: false)
        let zeichen: String
        if form.istNummeriert {
            zeichen = "\(nummer(form) ?? 1)."
        } else {
            zeichen = ["•", "◦", "▪"][Int(ebene) % 3]
        }
        let text = NSAttributedString(string: zeichen, attributes: [.font: schrift, .foregroundColor: UIColor.secondaryLabel])
        let breite = text.size().width
        let rechts = links + Abbildung.einzug(form) - 6
        let grundlinie = point.y + zeile.typographicBounds.minY + zeile.glyphOrigin.y
        text.draw(at: CGPoint(x: rechts - breite, y: grundlinie - schrift.ascender))
    }

    /// Die Nummer eines Punkts einer nummerierten Liste — wie
    /// `Schreibdokument::nummern` im Kern: gezählt je Zitattiefe und Ebene;
    /// ein Absatz, der kein Listenpunkt ist, beendet die Liste, ein flacherer
    /// Punkt beginnt die tieferen neu.
    private func nummer(_ form: Blockform) -> Int? {
        guard let speicher = textLayoutManager?.textContentManager as? NSTextContentStorage,
              let text = speicher.textStorage,
              let anfang = textElement?.elementRange?.location
        else { return nil }
        let stelle = speicher.offset(from: speicher.documentRange.location, to: anfang)
        return Self.nummer(in: text, absatzAnfang: stelle, form: form)
    }

    static func nummer(in text: NSAttributedString, absatzAnfang: Int, form: Blockform) -> Int {
        guard let ebene = form.listenebene else { return 1 }
        let s = text.string as NSString
        var zahl = 1
        var ende = absatzAnfang - 1 // das \n des Absatzes davor
        while ende >= 0 {
            let davor = s.range(of: "\n", options: [.literal, .backwards], range: NSRange(location: 0, length: ende))
            let anfang = davor.location == NSNotFound ? 0 : davor.location + 1
            let andere = Abbildung.blockform(text, anfang < ende ? anfang : ende)
            guard let andereEbene = andere.listenebene, andere.zitat == form.zitat, andereEbene >= ebene else { break }
            if andereEbene == ebene {
                guard andere.istNummeriert == form.istNummeriert else { break }
                zahl += 1
            }
            ende = anfang - 1
        }
        return zahl
    }
}
