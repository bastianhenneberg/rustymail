@preconcurrency import RustyMailKern

/// Ein Fehler des Kerns als Satz für die Person. Jeder Fall des Kerns hat hier
/// seinen Text; was sonst ankommt, ist ein Fehler der App und wird so benannt.
func alsMeldung(_ fehler: any Error) -> String {
    if let fehler = fehler as? AssistantError { return assistantMessage(fehler) }
    guard let fehler = fehler as? CoreError else {
        return "Unerwarteter Fehler in der App: \(type(of: fehler))"
    }
    switch fehler {
    case let .Unreachable(grund): return "Der Server ist nicht erreichbar: \(grund)"
    case let .LoginRejected(grund): return "Die Anmeldung wurde abgelehnt: \(grund)"
    case let .Unexpected(grund): return "Der Server antwortet unerwartet: \(grund)"
    case let .Store(grund): return "Der Speicher auf dem Gerät meldet: \(grund)"
    case let .NotFound(was): return "Nicht gefunden: \(was)"
    case let .NotYetBuilt(was): return "Das gibt es noch nicht: \(was)"
    case let .InvalidInput(grund): return grund
    case let .HubUnresponsive(grund): return "Keine Antwort: \(grund)"
    case .SendingUnclear: return "Ob die Mail beim letzten Versuch rausging, ist unklar."
    }
}
