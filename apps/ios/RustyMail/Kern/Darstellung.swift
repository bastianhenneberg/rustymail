import Foundation
import Observation
import SwiftUI

/// Hell, dunkel oder wie das System — das Wort steht so in der Datei.
enum Modus: String, CaseIterable, Sendable {
    case hell, dunkel, system

    var name: String {
        switch self {
        case .hell: T.appearanceLightIos
        case .dunkel: T.appearanceDarkIos
        case .system: T.appearanceSystemIos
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

/// Die gewählte Darstellung und das Farbschema, wie auf dem Desktop und unter
/// Android je ein Wort in einer eigenen Datei: Sie gehört dem Gerät, nicht dem Konto, und braucht
/// weder Kern noch Wanderung. Ohne Datei: wie das System, in
/// den Farben von iOS.
@MainActor
@Observable
final class Darstellung {
    private(set) var modus: Modus
    private(set) var schema: Farbschema
    private let datei: URL
    /// Liegt neben `datei`.
    private let schemadatei: URL

    init(datei: URL) {
        self.datei = datei
        schemadatei = datei.deletingLastPathComponent().appending(path: "farbschema")
        modus = Self.wort(datei).flatMap(Modus.init(rawValue:)) ?? .system
        schema = Self.wort(schemadatei).flatMap(Farbschema.init(rawValue:)) ?? .standard
    }

    func setzen(_ neu: Modus) {
        modus = neu
        Self.schreiben(neu.rawValue, datei)
    }

    func setzen(_ neu: Farbschema) {
        schema = neu
        Self.schreiben(neu.rawValue, schemadatei)
    }

    private static func wort(_ datei: URL) -> String? {
        (try? String(contentsOf: datei, encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Atomar geschrieben: Ein Abbruch mitten im Schreiben lässt die alte stehen.
    /// Scheitert es, gilt die Wahl bis zum nächsten Start.
    private static func schreiben(_ wort: String, _ datei: URL) {
        try? FileManager.default.createDirectory(at: datei.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? Data(wort.utf8).write(to: datei, options: .atomic)
    }
}
