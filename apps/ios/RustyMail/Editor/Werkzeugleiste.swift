import UIKit
@preconcurrency import RustyMailKern

/// Die Leiste über der Tastatur — wo iOS sie selbst für Formatierung zeigt.
/// Sie rollt seitlich: Auf einem schmalen Telefon passen nicht alle Knöpfe.
/// Was mehrere Werte hat (Absatzform, Größe, Farbe, Ausrichtung, Bild),
/// öffnet ein Menü.
final class Werkzeugleiste: UIInputView {
    struct Zustand: Equatable {
        var merkmale: Set<Bearbeitung.Merkmal> = []
        var absatzform: Bearbeitung.Absatzform?
        var zitat = false
        var verweis = false
        var kannZurueck = false
        var kannVor = false
    }

    /// Die Farben der Palette, wie der Kern sie schreibt.
    static let farben: [(String, String)] = [
        (T.colorRed, "#d0021b"), (T.colorOrange, "#e8710a"), (T.colorGreen, "#188038"),
        (T.colorBlue, "#1a73e8"), (T.colorPurple, "#8e24aa"), (T.colorGrey, "#5f6368"),
    ]

    private unowned let steuerung: EditorSteuerung
    private var knoepfe: [String: UIButton] = [:]
    /// The assistant and its line; hidden without a source.
    private var assistantParts: [UIView] = []

    @MainActor
    init(steuerung: EditorSteuerung) {
        self.steuerung = steuerung
        super.init(frame: CGRect(x: 0, y: 0, width: 320, height: 46), inputViewStyle: .keyboard)
        allowsSelfSizing = true
        accessibilityIdentifier = "werkzeugleiste"
        aufbauen()
    }

    required init?(coder: NSCoder) {
        nil
    }

    override var intrinsicContentSize: CGSize {
        CGSize(width: UIView.noIntrinsicMetric, height: 46)
    }

    func zeigen(_ zustand: Zustand) {
        markieren("fett", zustand.merkmale.contains(.fett))
        markieren("kursiv", zustand.merkmale.contains(.kursiv))
        markieren("unterstrichen", zustand.merkmale.contains(.unterstrichen))
        markieren("durchgestrichen", zustand.merkmale.contains(.durchgestrichen))
        markieren("aufzaehlung", zustand.absatzform == .aufzaehlung)
        markieren("nummeriert", zustand.absatzform == .nummeriert)
        if case .ueberschrift? = zustand.absatzform { markieren("absatzform", true) } else { markieren("absatzform", false) }
        markieren("zitat", zustand.zitat)
        markieren("verweis", zustand.verweis)
        knoepfe["rueckgaengig"]?.isEnabled = zustand.kannZurueck
        knoepfe["wiederholen"]?.isEnabled = zustand.kannVor
    }

    /// The assistant's entries, or `nil`: then there is no button.
    func assistant(_ menu: UIMenu?) {
        knoepfe["assistent"]?.menu = menu
        for part in assistantParts { part.isHidden = menu == nil }
    }

    private func markieren(_ kennung: String, _ an: Bool) {
        guard let knopf = knoepfe[kennung] else { return }
        knopf.isSelected = an
        knopf.backgroundColor = an ? UIColor.tintColor.withAlphaComponent(0.18) : .clear
        knopf.accessibilityValue = an ? T.onA11y : T.offA11y
    }

    // MARK: Aufbau

    private func aufbauen() {
        let rolle = UIScrollView()
        rolle.showsHorizontalScrollIndicator = false
        rolle.translatesAutoresizingMaskIntoConstraints = false
        let reihe = UIStackView()
        reihe.axis = .horizontal
        reihe.spacing = 2
        reihe.alignment = .center
        reihe.translatesAutoresizingMaskIntoConstraints = false
        addSubview(rolle)
        rolle.addSubview(reihe)
        NSLayoutConstraint.activate([
            rolle.leadingAnchor.constraint(equalTo: leadingAnchor),
            rolle.trailingAnchor.constraint(equalTo: trailingAnchor),
            rolle.topAnchor.constraint(equalTo: topAnchor),
            rolle.bottomAnchor.constraint(equalTo: bottomAnchor),
            reihe.leadingAnchor.constraint(equalTo: rolle.contentLayoutGuide.leadingAnchor, constant: 6),
            reihe.trailingAnchor.constraint(equalTo: rolle.contentLayoutGuide.trailingAnchor, constant: -6),
            reihe.topAnchor.constraint(equalTo: rolle.contentLayoutGuide.topAnchor),
            reihe.bottomAnchor.constraint(equalTo: rolle.contentLayoutGuide.bottomAnchor),
            reihe.heightAnchor.constraint(equalTo: rolle.frameLayoutGuide.heightAnchor),
        ])
        assistantParts = [menueknopf("assistent", "sparkles", T.assistant, UIMenu()), trenner()]
        for part in assistantParts {
            part.isHidden = true
            reihe.addArrangedSubview(part)
        }
        let s = steuerung
        for teil in [
            knopf("rueckgaengig", "arrow.uturn.backward", T.undo) { s.zurueck() },
            knopf("wiederholen", "arrow.uturn.forward", T.redo) { s.vor() },
            trenner(),
            knopf("fett", "bold", T.bold) { s.merkmal(.fett) },
            knopf("kursiv", "italic", T.italic) { s.merkmal(.kursiv) },
            knopf("unterstrichen", "underline", T.underlined) { s.merkmal(.unterstrichen) },
            knopf("durchgestrichen", "strikethrough", T.strikethrough) { s.merkmal(.durchgestrichen) },
            trenner(),
            menueknopf("absatzform", "textformat.size", T.paragraphStyle, UIMenu(children: [
                UIAction(title: T.text, image: UIImage(systemName: "text.alignleft")) { _ in s.absatzform(.absatz) },
                UIAction(title: T.heading1, image: UIImage(systemName: "1.square")) { _ in s.absatzform(.ueberschrift(1)) },
                UIAction(title: T.heading2, image: UIImage(systemName: "2.square")) { _ in s.absatzform(.ueberschrift(2)) },
                UIAction(title: T.heading3, image: UIImage(systemName: "3.square")) { _ in s.absatzform(.ueberschrift(3)) },
            ])),
            knopf("aufzaehlung", "list.bullet", T.bulletedList) { s.absatzform(.aufzaehlung) },
            knopf("nummeriert", "list.number", T.numberedList) { s.absatzform(.nummeriert) },
            knopf("ausruecken", "decrease.indent", T.outdent) { s.einruecken(-1) },
            knopf("einruecken", "increase.indent", T.indent) { s.einruecken(1) },
            knopf("zitat", "text.quote", T.blockQuote) { s.zitat() },
            trenner(),
            menueknopf("groesse", "textformat.size.larger", T.fontSize, UIMenu(children: [
                UIAction(title: T.sizeSmall) { _ in s.groesse(.small) },
                UIAction(title: T.sizeNormal) { _ in s.groesse(.normal) },
                UIAction(title: T.sizeLarge) { _ in s.groesse(.large) },
            ])),
            menueknopf("farbe", "paintpalette", T.textColor, UIMenu(children: Self.farben.map { name, wert in
                UIAction(title: name, image: Self.farbfleck(wert)) { _ in s.farbe(wert) }
            } + [UIAction(title: T.noColor, image: UIImage(systemName: "circle.slash")) { _ in s.farbe(nil) }])),
            menueknopf("ausrichtung", "text.aligncenter", T.alignment, UIMenu(children: [
                UIAction(title: T.alignLeft, image: UIImage(systemName: "text.alignleft")) { _ in s.ausrichtung(.left) },
                UIAction(title: T.alignMiddle, image: UIImage(systemName: "text.aligncenter")) { _ in s.ausrichtung(.center) },
                UIAction(title: T.alignRight, image: UIImage(systemName: "text.alignright")) { _ in s.ausrichtung(.right) },
            ])),
            knopf("verweis", "link", T.link) { Task { await s.verweisFragen() } },
            menueknopf("bild", "photo", T.insertImage, UIMenu(children: [
                UIAction(title: T.fromPhotos, image: UIImage(systemName: "photo.on.rectangle")) { _ in s.bildWahl = .fotos },
                UIAction(title: T.fromFiles, image: UIImage(systemName: "folder")) { _ in s.bildWahl = .datei },
            ])),
            knopf("formatierungEntfernen", "eraser", T.clearFormatting) { s.formatierungEntfernen() },
            trenner(),
            knopf("tastaturZu", "keyboard.chevron.compact.down", T.hideKeyboard) { s.tastaturZu() },
        ] {
            reihe.addArrangedSubview(teil)
        }
    }

    private func knopf(_ kennung: String, _ symbol: String, _ name: String, _ tun: @escaping @MainActor () -> Void) -> UIButton {
        let knopf = UIButton(type: .system, primaryAction: UIAction(image: UIImage(systemName: symbol)) { _ in tun() })
        einrichten(knopf, kennung, name)
        return knopf
    }

    private func menueknopf(_ kennung: String, _ symbol: String, _ name: String, _ menue: UIMenu) -> UIButton {
        let knopf = UIButton(type: .system)
        knopf.setImage(UIImage(systemName: symbol), for: .normal)
        knopf.menu = menue
        knopf.showsMenuAsPrimaryAction = true
        einrichten(knopf, kennung, name)
        return knopf
    }

    private func einrichten(_ knopf: UIButton, _ kennung: String, _ name: String) {
        knopf.accessibilityIdentifier = kennung
        knopf.accessibilityLabel = name
        knopf.layer.cornerRadius = 8
        knopf.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            knopf.widthAnchor.constraint(equalToConstant: 40),
            knopf.heightAnchor.constraint(equalToConstant: 38),
        ])
        knoepfe[kennung] = knopf
    }

    private func trenner() -> UIView {
        let strich = UIView()
        strich.backgroundColor = .separator
        strich.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            strich.widthAnchor.constraint(equalToConstant: 1),
            strich.heightAnchor.constraint(equalToConstant: 22),
        ])
        return strich
    }

    private static func farbfleck(_ wert: String) -> UIImage? {
        guard let farbe = Abbildung.farbe(wert) else { return nil }
        return UIImage(systemName: "circle.fill")?.withTintColor(farbe, renderingMode: .alwaysOriginal)
    }
}
