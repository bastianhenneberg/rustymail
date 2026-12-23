@preconcurrency import RustyMailKern

/// Ein Fehler des Kerns als Satz für die Person. Jeder Fall des Kerns hat hier
/// seinen Text; was sonst ankommt, ist ein Fehler der App und wird so benannt.
func alsMeldung(_ fehler: any Error) -> String {
    if let fehler = fehler as? Assistentfehler { return assistantMessage(fehler) }
    guard let fehler = fehler as? Fehler else {
        return "Unerwarteter Fehler in der App: \(type(of: fehler))"
    }
    switch fehler {
    case let .NichtErreichbar(grund): return "Der Server ist nicht erreichbar: \(grund)"
    case let .AnmeldungAbgelehnt(grund): return "Die Anmeldung wurde abgelehnt: \(grund)"
    case let .Unerwartet(grund): return "Der Server antwortet unerwartet: \(grund)"
    case let .Speicher(grund): return "Der Speicher auf dem Gerät meldet: \(grund)"
    case let .NichtGefunden(was): return "Nicht gefunden: \(was)"
    case let .NochNichtGebaut(was): return "Das gibt es noch nicht: \(was)"
    case let .Eingabe(grund): return grund
    case let .MitteStumm(grund): return "Keine Antwort: \(grund)"
    case .VersandUnklar: return "Ob die Mail beim letzten Versuch rausging, ist unklar."
    }
}
