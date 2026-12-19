// Erzeugt aus farben/bienenstock.json — nicht von Hand ändern.
// Neu: FARBEN_SCHREIBEN=1 cargo test -p rustymail-desktop swift_werte

import SwiftUI
import UIKit

/// Das Farbschema „Bienenstock“, hell und dunkel.
enum Bienenstock {
    /// Hintergrund der Listen und der Mail.
    static let grund = farbe(hell: 0xFFFFFFFF, dunkel: 0x1E2127FF)
    /// Abgesetzte Flächen.
    static let flaeche = farbe(hell: 0xF3F1ECFF, dunkel: 0x282C34FF)
    /// Text.
    static let text = farbe(hell: 0x1E2127FF, dunkel: 0xDCDFE4FF)
    /// Nebensächliches: Zeiten, Hinweise.
    static let gedaempft = farbe(hell: 0x5C626CFF, dunkel: 0x9AA1ACFF)
    /// Trennlinien.
    static let linie = farbe(hell: 0xE3DED2FF, dunkel: 0x3E4451FF)
    /// Hauptknöpfe — nur als Fläche.
    static let honig = farbe(hell: 0xFABE00FF, dunkel: 0xFABE00FF)
    /// Schrift auf Honig.
    static let aufHonig = farbe(hell: 0x000000FF, dunkel: 0x000000FF)
    /// Akzent als Schrift oder Symbol.
    static let akzentschrift = farbe(hell: 0x875F00FF, dunkel: 0xFABE00FF)
    /// Punkt ungelesener Mails.
    static let ungelesen = farbe(hell: 0x875F00FF, dunkel: 0xFABE00FF)
    /// Gewählte Zeile.
    static let auswahl = farbe(hell: 0xFABE0033, dunkel: 0xFABE0024)
    /// Verweise.
    static let verweis = farbe(hell: 0x1D5FD6FF, dunkel: 0x61AFEFFF)
    /// Fehler, als Schrift.
    static let fehler = farbe(hell: 0xA81818FF, dunkel: 0xE88890FF)
    /// Stern, Schlummern, Warnung.
    static let warnung = farbe(hell: 0x9A4D0EFF, dunkel: 0xE8914AFF)
    /// Erfolg, als Schrift.
    static let erfolg = farbe(hell: 0x3F6B1FFF, dunkel: 0x98C379FF)
    /// Markierter Text.
    static let markierung = farbe(hell: 0xFABE0066, dunkel: 0xFABE0040)
    /// Schreibmarke.
    static let marke = farbe(hell: 0x875F00FF, dunkel: 0xFABE00FF)
    /// Zeile unter dem Finger.
    static let unterZeiger = farbe(hell: 0xEFEBE1FF, dunkel: 0x282C34FF)

    /// Werte als RRGGBBAA. Folgt hell und dunkel von selbst.
    private static func farbe(hell: UInt32, dunkel: UInt32) -> Color {
        Color(uiColor: UIColor { merkmale in
            let wert = merkmale.userInterfaceStyle == .dark ? dunkel : hell
            return UIColor(
                red: CGFloat((wert >> 24) & 0xFF) / 255,
                green: CGFloat((wert >> 16) & 0xFF) / 255,
                blue: CGFloat((wert >> 8) & 0xFF) / 255,
                alpha: CGFloat(wert & 0xFF) / 255
            )
        })
    }
}
