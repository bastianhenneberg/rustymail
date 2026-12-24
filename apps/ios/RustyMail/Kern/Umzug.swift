@preconcurrency import RustyMailKern

/// Ein Umzug, den die Person zurücknehmen kann: was die Leiste sagt, und die
/// Quittung des Kerns für `verschiebenRueckgaengig`. Ohne Quittung (nichts
/// mit Message-ID dabei) gibt es kein Rückgängig, nur den Satz.
struct Quittung: Equatable, Sendable {
    let text: String
    let verschiebung: MoveReceipt?
}

/// Wohin Archivieren und Löschen gehen.
enum Ziel: Sendable {
    case archiv, papierkorb

    var rolle: FolderRole {
        switch self {
        case .archiv: .archive
        case .papierkorb: .trash
        }
    }

    /// The receipt's sentence for so many conversations.
    var satz: (Int) -> String {
        switch self {
        case .archiv: T.threadsArchived
        case .papierkorb: T.threadsDeleted
        }
    }
}

extension KernDienst {
    /// Bringt Gespräche ins Archiv oder in den Papierkorb — mit Quittung, also
    /// zurücknehmbar. Den Zielordner sucht der Kern, auch auf Servern, die
    /// seine Rolle nicht nennen.
    func umziehen(ordnerId: String, threadIds: [String], ziel: Ziel) async throws -> Quittung {
        quittung(try await gespraecheWegraeumen(ordnerId: ordnerId, threadIds: threadIds, ziel: ziel.rolle), ziel.satz)
    }
}

/// „1 Gespräch archiviert", „3 Gespräche verschoben nach Rechnungen": `satz`
/// gets the number of conversations and makes the whole sentence of it.
///
/// If the core stopped halfway, undo is there for what moved, and the
/// sentence says why the rest did not.
func quittung(_ verschiebung: MoveReceipt, _ satz: (Int) -> String) -> Quittung {
    let receipt = completeReceipt(verschiebung, satz)
    guard let reason = verschiebung.failure else { return receipt }
    return Quittung(text: T.receiptStopped(receipt.text, reason), verschiebung: receipt.verschiebung)
}

private func completeReceipt(_ verschiebung: MoveReceipt, _ satz: (Int) -> String) -> Quittung {
    let satz = satz(Int(verschiebung.threads))
    let ohne = Int(verschiebung.withoutId)
    if verschiebung.messageIds.isEmpty {
        return Quittung(text: T.receiptNotUndoable(satz), verschiebung: nil)
    }
    if ohne > 0 {
        return Quittung(text: T.receiptSomeStay(satz, ohne), verschiebung: verschiebung)
    }
    return Quittung(text: satz, verschiebung: verschiebung)
}

/// Die Kennung des Kontos steckt vorn in jeder Ordnerkennung (`<konto>/<pfad>`).
func kontoKennung(ausOrdner ordnerId: String) -> String {
    String(ordnerId.prefix { $0 != "/" })
}

/// What the server refused to move or delete, with the core's sentence.
struct Refusal: Equatable {
    let text: String
    let refused: RefusedMoves
}
