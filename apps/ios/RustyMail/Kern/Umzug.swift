@preconcurrency import RustyMailKern

/// Ein Umzug, den die Person zurücknehmen kann: was die Leiste sagt, und die
/// Quittung des Kerns für `verschiebenRueckgaengig`. Ohne Quittung (nichts
/// mit Message-ID dabei) gibt es kein Rückgängig, nur den Satz.
struct Quittung: Equatable, Sendable {
    let text: String
    let verschiebung: Verschiebung?
}

/// Wohin Archivieren und Löschen gehen.
enum Ziel: Sendable {
    case archiv, papierkorb

    var rolle: Ordnerrolle {
        switch self {
        case .archiv: .archiv
        case .papierkorb: .papierkorb
        }
    }

    var verb: String {
        switch self {
        case .archiv: "archiviert"
        case .papierkorb: "gelöscht"
        }
    }
}

extension KernDienst {
    /// Bringt Gespräche ins Archiv oder in den Papierkorb — mit Quittung, also
    /// zurücknehmbar. Den Zielordner sucht der Kern, auch auf Servern, die
    /// seine Rolle nicht nennen.
    func umziehen(ordnerId: String, threadIds: [String], ziel: Ziel) async throws -> Quittung {
        quittung(try await gespraecheWegraeumen(ordnerId: ordnerId, threadIds: threadIds, ziel: ziel.rolle), ziel.verb)
    }
}

/// „1 Gespräch archiviert", „3 Gespräche verschoben nach Rechnungen".
func quittung(_ verschiebung: Verschiebung, _ was: String) -> Quittung {
    let satz = "\(anzahlGespraeche(Int(verschiebung.gespraeche))) \(was)"
    let ohne = Int(verschiebung.ohneKennung)
    if verschiebung.messageIds.isEmpty {
        return Quittung(text: "\(satz) — nicht zurücknehmbar (ohne Message-ID)", verschiebung: nil)
    }
    if ohne > 0 {
        return Quittung(text: "\(satz) — \(ohne) davon ohne Message-ID, die bleiben", verschiebung: verschiebung)
    }
    return Quittung(text: satz, verschiebung: verschiebung)
}

func anzahlGespraeche(_ anzahl: Int) -> String {
    anzahl == 1 ? "1 Gespräch" : "\(anzahl) Gespräche"
}

/// Die Kennung des Kontos steckt vorn in jeder Ordnerkennung (`<konto>/<pfad>`).
func kontoKennung(ausOrdner ordnerId: String) -> String {
    String(ordnerId.prefix { $0 != "/" })
}
