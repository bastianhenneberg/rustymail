import SwiftUI
import UIKit

/// In welchen Farben, unabhängig von hell und dunkel — das Wort steht so in der Datei.
enum Farbschema: String, CaseIterable, Sendable {
    case standard, bienenstock

    var name: String {
        switch self {
        case .standard: T.colorSchemeStandard
        case .bienenstock: T.colorSchemeBeehive
        }
    }

    var farben: Farben {
        switch self {
        case .standard: .standard
        case .bienenstock: .bienenstock
        }
    }
}

/// Farben mit einer Bedeutung. `nil` heisst: wie iOS es von sich aus macht.
///
/// „Bienenstock“: Honig heisst „hier handeln, das ist neu“, Orange „gemerkt
/// oder Achtung“, Rot „Fehler“. Honig ist nur Fläche, nie Schrift — auf Weiss
/// wäre er nicht lesbar; dort steht die Akzentschrift.
struct Farben: Equatable, Sendable {
    /// Knöpfe, Symbole, Schalter.
    let akzent: Color?
    let text: Color
    let gedaempft: Color
    /// Noch leiser als gedämpft: wo ein Treffer liegt.
    let leise: Color
    /// Hintergrund der Listen und der Mail.
    let grund: Color?
    /// Formulare: der Grund und die Zeilen darauf.
    let formgrund: Color?
    let formzeile: Color?
    /// Abgesetztes im Text, etwa die Hinweise über einer Mail.
    let flaeche: Color
    /// A chosen row of the list.
    let gewaehlt: Color
    let linie: Color?
    /// Der Knopf, um den es auf dem Bildschirm geht.
    let hauptknopf: Color?
    let aufHauptknopf: Color
    let ungelesen: Color
    /// Wie viele Mails ungelesen sind; ohne Fläche steht nur die Zahl da.
    let zaehler: Color?
    let verweis: Color?
    let stern: Color
    let warnung: Color
    let fehler: Color
    let aufFehler: Color
    /// Wo der Suchbegriff steht, zusätzlich zur fetten Schrift.
    let trefferschrift: Color?
    let treffergrund: Color
    /// Nach rechts gewischt: „Archivieren“, mit weisser Schrift.
    let archivieren: Color
    /// „Rückgängig“ auf der dunklen Leiste unten.
    let rueckgaengig: Color

    static let standard = Farben(
        akzent: nil,
        text: .primary,
        gedaempft: .secondary,
        leise: Color(uiColor: .tertiaryLabel),
        grund: nil,
        formgrund: nil,
        formzeile: nil,
        flaeche: Color(uiColor: .secondarySystemBackground),
        gewaehlt: Color(uiColor: .secondarySystemBackground),
        linie: nil,
        hauptknopf: nil,
        aufHauptknopf: .white,
        ungelesen: .accentColor,
        zaehler: nil,
        verweis: nil,
        stern: .yellow,
        warnung: .orange,
        fehler: .red,
        aufFehler: .white,
        trefferschrift: nil,
        treffergrund: .yellow.opacity(0.35),
        archivieren: .indigo,
        rueckgaengig: .yellow
    )

    static let bienenstock = Farben(
        akzent: Bienenstock.akzentschrift,
        text: Bienenstock.text,
        gedaempft: Bienenstock.gedaempft,
        leise: Bienenstock.gedaempft,
        grund: Bienenstock.grund,
        // Wie bei iOS üblich: hell weisse Zeilen auf Grau, dunkel hellere auf Dunkel.
        formgrund: jeNach(hell: Bienenstock.flaeche, dunkel: Bienenstock.grund),
        formzeile: jeNach(hell: Bienenstock.grund, dunkel: Bienenstock.flaeche),
        flaeche: Bienenstock.flaeche,
        gewaehlt: Bienenstock.auswahl,
        linie: Bienenstock.linie,
        hauptknopf: Bienenstock.honig,
        aufHauptknopf: Bienenstock.aufHonig,
        ungelesen: Bienenstock.ungelesen,
        zaehler: Bienenstock.honig,
        verweis: Bienenstock.verweis,
        stern: Bienenstock.warnung,
        warnung: Bienenstock.warnung,
        fehler: Bienenstock.fehler,
        aufFehler: Bienenstock.grund,
        trefferschrift: Bienenstock.text,
        // So kräftig wie am Desktop.
        treffergrund: Bienenstock.warnung.opacity(0.28),
        // Unter weisser Schrift in beiden Fassungen das dunkle Honig.
        archivieren: jeNach(hell: Bienenstock.akzentschrift, dunkel: inHell(Bienenstock.akzentschrift)),
        rueckgaengig: Bienenstock.honig
    )

    private static func jeNach(hell: Color, dunkel: Color) -> Color {
        let (hell, dunkel) = (UIColor(hell), UIColor(dunkel))
        return Color(uiColor: UIColor { merkmale in
            (merkmale.userInterfaceStyle == .dark ? dunkel : hell).resolvedColor(with: merkmale)
        })
    }

    private static func inHell(_ farbe: Color) -> Color {
        Color(uiColor: UIColor(farbe).resolvedColor(with: UITraitCollection(userInterfaceStyle: .light)))
    }
}

extension EnvironmentValues {
    /// Die Farben des gewählten Schemas, für jeden Bildschirm.
    @Entry var farben = Farben.standard
}

extension View {
    /// Schrift und Nebensächliches (`.secondary`) in den Farben des Schemas.
    /// Nicht um Knöpfe: Die trügen sonst die Textfarbe statt des Akzents.
    func schemaschrift(_ farben: Farben) -> some View {
        foregroundStyle(farben.text, farben.gedaempft, farben.leise)
    }

    /// Der Grund einer Liste oder eines Formulars; ohne Angabe bleibt der von iOS.
    func schemagrund(_ farbe: Color?) -> some View {
        scrollContentBackground(farbe == nil ? .automatic : .hidden)
            .background(farbe ?? .clear)
    }

    /// Eine Zeile ohne eigenen Grund: Der von `schemagrund` scheint durch. Eine
    /// Zelle mit eigenem behielte ihn, wenn hell und dunkel wechseln, während
    /// ein anderer Bildschirm die Liste verdeckt.
    func durchsichtigeZeile(_ grund: Color?) -> some View {
        listRowBackground(grund == nil ? nil : Color.clear)
    }

    /// Like `durchsichtigeZeile`; a chosen row stands out from the others.
    func listenzeile(_ farben: Farben, chosen: Bool) -> some View {
        // Always the same kind of view: the list does not take over another one
        // for a row on screen, and branches would build the row anew at every tap.
        let ground: Zeilengrund? = chosen ? Zeilengrund(farbe: UIColor(farben.gewaehlt))
            : farben.grund.map { _ in Zeilengrund(farbe: .clear) }
        return listRowBackground(ground)
    }

    /// Der Grund der Zeilen eines Formulars; ohne Angabe bleibt der von iOS.
    func schemazeile(_ farbe: Color?) -> some View {
        listRowBackground(farbe.map { Zeilengrund(farbe: UIColor($0)) })
    }
}

/// Eine Fläche, deren Farbe UIKit bei jedem Wechsel von hell und dunkel selbst
/// neu auflöst. Eine `Color` als Zeilengrund frischt SwiftUI nicht verlässlich
/// auf: Karten blieben weiss auf dunklem Grund, samt heller Schrift darauf.
private struct Zeilengrund: UIViewRepresentable {
    let farbe: UIColor

    func makeUIView(context: Context) -> UIView {
        let flaeche = UIView()
        flaeche.isUserInteractionEnabled = false
        flaeche.backgroundColor = farbe
        return flaeche
    }

    func updateUIView(_ flaeche: UIView, context: Context) {
        flaeche.backgroundColor = farbe
    }
}
