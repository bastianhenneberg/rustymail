import QuartzCore
import UIKit

/// Nimmt die Rückrufe der Textfläche entgegen — Delegat für Text, Speicher
/// und Layout — und reicht sie an die `EditorSteuerung`. Ein eigenes
/// `NSObject`, weil die Steuerung ein beobachtbares Modell ist.
final class Vermittler: NSObject, UITextViewDelegate, NSTextStorageDelegate, NSTextLayoutManagerDelegate {
    private unowned let steuerung: EditorSteuerung
    /// Nach Eingabe am Ende einer Überschrift: Der neue Absatz wird Text.
    private var absatzNachUeberschrift: Int?
    private var bildtakt: CADisplayLink?

    @MainActor
    init(steuerung: EditorSteuerung) {
        self.steuerung = steuerung
    }

    // MARK: Text

    func textView(_ textView: UITextView, shouldChangeTextIn bereich: NSRange, replacementText neu: String) -> Bool {
        steuerung.tastendruckBeginnt()
        let speicher = textView.textStorage
        let s = speicher.string as NSString

        // Eingabe in einem leeren Listenpunkt beendet die Liste, statt einen leeren Punkt anzuhängen.
        if neu == "\n", bereich.length == 0 {
            let absatz = Abbildung.absaetze(s, in: bereich)[0]
            let form = Bearbeitung.absaetze(speicher, bereich, endform: steuerung.endform)[0].form
            if form.listenebene != nil, absatz.length == 0 {
                steuerung.einruecken(-1)
                return false
            }
            if form.istUeberschrift, bereich.location == NSMaxRange(absatz) {
                absatzNachUeberschrift = bereich.location + 1
            }
        }

        // Rücktaste am Anfang eines Listenpunkts nimmt erst die Liste weg.
        if neu.isEmpty, bereich.length == 1, textView.selectedRange.length == 0,
           textView.selectedRange.location == NSMaxRange(bereich), s.character(at: bereich.location) == 0x0A {
            let hier = Abbildung.blockform(speicher, NSMaxRange(bereich) < s.length ? NSMaxRange(bereich) : bereich.location)
            if hier.listenebene != nil, NSMaxRange(bereich) < s.length {
                steuerung.absatzform(.absatz)
                return false
            }
        }

        // Neben einem bewahrten Block wird nicht in ihn hinein geschrieben,
        // sondern in einen neuen Absatz davor oder dahinter.
        if !neu.isEmpty, !neu.contains("\n"), bereich.length == 0 {
            let absatz = Abbildung.absaetze(s, in: bereich)[0]
            if absatz.length > 0, speicher.attribute(.attachment, at: absatz.location, effectiveRange: nil) is BewahrtAnhang {
                let davor = bereich.location == absatz.location
                textView.replace(textView.selectedTextRange ?? UITextRange(), withText: davor ? neu + "\n" : "\n" + neu)
                if davor {
                    textView.selectedRange = NSRange(location: bereich.location + (neu as NSString).length, length: 0)
                }
                return false
            }
        }
        return true
    }

    func textViewDidChange(_ textView: UITextView) {
        if let stelle = absatzNachUeberschrift {
            absatzNachUeberschrift = nil
            let speicher = textView.textStorage
            let s = speicher.string as NSString
            let absatz = Abbildung.absaetze(s, in: NSRange(location: min(stelle, s.length), length: 0))[0]
            let ganz = Abbildung.mitZeilenende(absatz, s.length)
            let form = Abbildung.blockform(speicher, max(stelle - 1, 0)).mit(art: .paragraph)
            if ganz.length > 0 {
                speicher.addAttribute(.rmBlock, value: form, range: ganz)
                Abbildung.darstellen(speicher, ganz)
            } else {
                steuerung.endform = form
            }
            steuerung.nachAuswahl()
        }
        steuerung.listenNeuZeichnen(ab: max(textView.selectedRange.location - 1, 0))
        steuerung.textGeaendert()
        if steuerung.wartetAufBild {
            bildtakt?.invalidate()
            let takt = CADisplayLink(target: self, selector: #selector(bild(_:)))
            takt.add(to: .main, forMode: .common)
            bildtakt = takt
        }
    }

    func textViewDidChangeSelection(_ textView: UITextView) {
        steuerung.nachAuswahl()
    }

    @objc private func bild(_ takt: CADisplayLink) {
        takt.invalidate()
        bildtakt = nil
        steuerung.gezeichnet(CACurrentMediaTime())
    }

    // MARK: Speicher

    /// Nach Tippen, Einfügen, Löschen: die berührten Absätze neu darstellen.
    /// Hier dürfen Attribute geändert werden, Zeichen nicht.
    nonisolated func textStorage(
        _ textStorage: NSTextStorage,
        willProcessEditing editedMask: NSTextStorage.EditActions,
        range editedRange: NSRange,
        changeInLength delta: Int
    ) {
        guard editedMask.contains(.editedCharacters) else { return }
        Abbildung.darstellen(textStorage, editedRange)
    }

    // MARK: Layout

    nonisolated func textLayoutManager(
        _ textLayoutManager: NSTextLayoutManager,
        textLayoutFragmentFor location: any NSTextLocation,
        in textElement: NSTextElement
    ) -> NSTextLayoutFragment {
        Absatzfragment(textElement: textElement, range: textElement.elementRange)
    }
}
