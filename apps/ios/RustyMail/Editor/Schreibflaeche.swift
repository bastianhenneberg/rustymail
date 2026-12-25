import SwiftUI
import UIKit

/// Die Textfläche des Editors: ein `UITextView` mit TextKit 2.
///
/// **Warum keine SwiftUI-`TextEditor` mit `AttributedString`:** Die kann
/// formatierten Text erst ab iOS 26, die App läuft ab iOS 18. Und auch dort
/// fehlen ihr, was eine Mail braucht: Bilder im Text (`NSTextAttachment`),
/// nicht bearbeitbare Blöcke (eine Tabellen-Signatur), eine Leiste über der
/// Tastatur (`inputAccessoryView`) und ein eigenes Einfügen, das HTML erst
/// durch den Kern schickt.
final class Schreibflaeche: UITextView {
    weak var steuerung: EditorSteuerung?

    override init(frame: CGRect, textContainer: NSTextContainer?) {
        super.init(frame: frame, textContainer: textContainer)
        // Hell/Dunkel: Die Schnappschüsse bewahrter Blöcke neu machen.
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (flaeche: Schreibflaeche, _: UITraitCollection) in
            flaeche.steuerung?.bewahrtAufnehmen(neu: true)
        }
    }

    // Erst im Fenster kann WebKit die bewahrten Blöcke ablichten.
    override func didMoveToWindow() {
        super.didMoveToWindow()
        steuerung?.bewahrtAufnehmen()
    }

    private var gelegteBreite: CGFloat = 0

    // Nur wenn sich die Breite ändert — nicht bei jedem Rollen.
    override func layoutSubviews() {
        super.layoutSubviews()
        guard abs(bounds.width - gelegteBreite) > 1 else { return }
        gelegteBreite = bounds.width
        steuerung?.bewahrtAufnehmen()
    }

    required init?(coder: NSCoder) {
        nil
    }

    override func paste(_ sender: Any?) {
        if steuerung?.einfuegenAusAblage() == true { return }
        super.paste(sender)
    }

    override func copy(_ sender: Any?) {
        if steuerung?.kopieren() == true { return }
        super.copy(sender)
    }

    override func cut(_ sender: Any?) {
        guard let auswahl = selectedTextRange, steuerung?.kopieren() == true else {
            super.cut(sender)
            return
        }
        replace(auswahl, withText: "")
    }

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(paste(_:)), isEditable {
            let ablage = UIPasteboard.general
            return ablage.hasStrings || ablage.hasImages || ablage.contains(pasteboardTypes: ["public.html"])
        }
        return super.canPerformAction(action, withSender: sender)
    }

    override var keyCommands: [UIKeyCommand]? {
        [
            UIKeyCommand(title: T.bold, action: #selector(fettTaste), input: "b", modifierFlags: .command),
            UIKeyCommand(title: T.italic, action: #selector(kursivTaste), input: "i", modifierFlags: .command),
            UIKeyCommand(title: T.underlined, action: #selector(unterstrichenTaste), input: "u", modifierFlags: .command),
            UIKeyCommand(title: T.link, action: #selector(verweisTaste), input: "k", modifierFlags: .command),
        ]
    }

    @objc private func fettTaste() { steuerung?.merkmal(.fett) }
    @objc private func kursivTaste() { steuerung?.merkmal(.kursiv) }
    @objc private func unterstrichenTaste() { steuerung?.merkmal(.unterstrichen) }
    @objc private func verweisTaste() { Task { [steuerung] in await steuerung?.verweisFragen() } }
}

/// Der Editor als SwiftUI-Ansicht. Den Inhalt hält die `EditorSteuerung`,
/// nicht die Ansicht: Sie überlebt ein Neuzeichnen und lässt sich ohne
/// Bildschirm prüfen.
struct EditorFeld: UIViewRepresentable {
    let steuerung: EditorSteuerung
    var kennung = "text"
    var mitLeiste = true
    @Environment(\.farben) private var farben

    func makeUIView(context: Context) -> Schreibflaeche {
        let flaeche = Schreibflaeche(usingTextLayoutManager: true)
        flaeche.accessibilityIdentifier = kennung
        flaeche.backgroundColor = .clear
        flaeche.allowsEditingTextAttributes = false
        flaeche.alwaysBounceVertical = true
        flaeche.keyboardDismissMode = .interactive
        flaeche.textContainerInset = UIEdgeInsets(top: 10, left: 8, bottom: 24, right: 8)
        flaeche.linkTextAttributes = [.foregroundColor: UIColor.tintColor, .underlineStyle: NSUnderlineStyle.single.rawValue]
        flaeche.dataDetectorTypes = []
        steuerung.verbinden(flaeche, mitLeiste: mitLeiste)
        return flaeche
    }

    /// Schreibmarke, Verweise und die Leiste folgen dem Farbschema; `nil` ist das Blau von iOS.
    func updateUIView(_ flaeche: Schreibflaeche, context: Context) {
        let akzent = farben.akzent.map { UIColor($0) }
        flaeche.tintColor = akzent
        flaeche.inputAccessoryView?.tintColor = akzent
        flaeche.linkTextAttributes[.foregroundColor] = farben.verweis.map { UIColor($0) } ?? .tintColor
    }

    static func dismantleUIView(_ flaeche: Schreibflaeche, coordinator: ()) {
        flaeche.steuerung?.trennen(flaeche)
    }
}
