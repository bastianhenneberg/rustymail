import CoreGraphics

/// Wie hoch das Blatt einer Mail ist: so hoch wie ihr Inhalt. Gerollt wird das
/// Gespräch, nicht das Blatt.
///
/// WebKit meldet nie weniger, als das Blatt hoch ist — es kann also nur
/// wachsen. Eine Mail, die sich nach der Höhe des Fensters richtet
/// (`100vh` und darunter noch etwas), wüchse dabei mit jedem Schritt weiter.
struct Blatthoehe: Equatable {
    private(set) var hoehe: CGFloat
    /// Die Höhen seit dem Anfang oder, sobald die Mail steht, seitdem.
    private var stufen: [CGFloat] = []
    private var steht = false
    private var fest = false

    /// So viele Stufen, solange Bilder nachkommen; danach wartet es, bis alles da ist.
    private static let beimLaden = 12

    init(_ anfang: CGFloat = 1) {
        hoehe = max(1, anfang)
    }

    /// Der Inhalt ist jetzt so hoch. `true`: Die Höhe des Blatts hat sich geändert.
    mutating func gemessen(_ inhalt: CGFloat) -> Bool {
        let neu = inhalt.rounded(.up)
        guard !fest, neu > hoehe, steht || stufen.count < Self.beimLaden else { return false }
        stufen.append(neu)
        hoehe = neu
        if steht, let anfang = gleicherSchritt {
            // Dreimal um dasselbe Stück: Die Mail läuft ihrem eigenen Fenster nach.
            hoehe = anfang
            fest = true
        }
        return true
    }

    /// Alles geladen, auch die Bilder.
    mutating func fertig() {
        guard !steht else { return }
        steht = true
        stufen = [hoehe]
    }

    private var gleicherSchritt: CGFloat? {
        guard stufen.count >= 4 else { return nil }
        let letzte = Array(stufen.suffix(4))
        let schritt = letzte[1] - letzte[0]
        let gleich = abs(letzte[2] - letzte[1] - schritt) <= 1 && abs(letzte[3] - letzte[2] - schritt) <= 1
        return gleich ? letzte[0] : nil
    }
}
