/// Wie es um ältere Mails vom Server steht.
enum Nachschub: Equatable {
    /// Die Liste ist noch nicht gelesen; was dasteht, gehört zur alten Wahl.
    case wartet
    case bereit
    case laeuft
    /// Der letzte brachte keine neue Zeile: Alles gehörte zu Gesprächen, die schon dastehen.
    case aufKnopfdruck
    case offline
    case gescheitert(String)
}

/// Was unter der letzten Zeile steht.
enum Listenende: Equatable {
    /// Die nächste Seite liegt schon auf dem Gerät.
    case blaettert
    /// Ältere kommen vom Server.
    case laedt
    case knopf
    case offline
    case fehler(String)
    case alles
}

extension PostfachModell {
    /// Von allein holt die Liste nur in „Neueste zuerst“ ohne Filter nach. Bei
    /// „Älteste zuerst“ gehört das Nachgeholte an den Anfang, und ein Filter,
    /// der nichts findet, zöge sonst den ganzen Ordner herunter; dort steht ein
    /// Knopf über der Liste (``nachholhinweis``).
    var listenende: Listenende? {
        if laedt || istEntwuerfe { return nil }
        if weitereMarke != nil { return .blaettert }
        guard listeInVorgabe else { return nil }
        switch nachschub {
        case .wartet: return nil
        case .laeuft: return .laedt
        case _ where !aeltereBeimServer: return geblaettert && !zeilen.isEmpty ? .alles : nil
        case .bereit: return .laedt
        case .aufKnopfdruck: return .knopf
        case .offline: return .offline
        case let .gescheitert(grund): return .fehler(grund)
        }
    }

    /// Über der Liste, solange sie gefiltert oder anders sortiert ist und beim
    /// Server noch ältere Mails liegen können.
    var nachholhinweis: Listenende? {
        guard listeWaehlbar, !listeInVorgabe, aeltereBeimServer, !laedt else { return nil }
        return switch nachschub {
        case .laeuft: .laedt
        case .offline: .offline
        case let .gescheitert(grund): .fehler(grund)
        case .wartet, .bereit, .aufKnopfdruck: .knopf
        }
    }
}
