import Foundation
import Observation
import SwiftUI

/// Hell, dunkel oder wie das System — das Wort steht so in der Datei.
enum Modus: String, CaseIterable, Sendable {
    case hell, dunkel, system

    var name: String {
        switch self {
        case .hell: "Hell"
        case .dunkel: "Dunkel"
        case .system: "Wie das System"
        }
    }

    /// `nil`: das System entscheidet.
    var farbschema: ColorScheme? {
        switch self {
        case .hell: .light
        case .dunkel: .dark
        case .system: nil
        }
    }
}

/// Die gewählte Darstellung, wie auf dem Desktop und unter Android ein Wort in
/// einer eigenen Datei: Sie gehört dem Gerät, nicht dem Konto, und braucht
/// weder Kern noch Wanderung. Ohne Datei: wie das System.
@MainActor
@Observable
final class Darstellung {
    private(set) var modus: Modus
    private let datei: URL

    init(datei: URL) {
        self.datei = datei
        let wort = (try? String(contentsOf: datei, encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines)
        modus = wort.flatMap(Modus.init(rawValue:)) ?? .system
    }

    /// Atomar geschrieben: Ein Abbruch mitten im Schreiben lässt die alte stehen.
    /// Scheitert es, gilt die Wahl bis zum nächsten Start.
    func setzen(_ neu: Modus) {
        modus = neu
        try? FileManager.default.createDirectory(at: datei.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? Data(neu.rawValue.utf8).write(to: datei, options: .atomic)
    }
}
