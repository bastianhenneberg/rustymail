@preconcurrency import RustyMailKern

/// Ein Bildschirm im Stapel über dem Postfach. Kein Geheimnis darin.
enum Route: Hashable {
    case gespraech(ordnerId: String, threadId: String, betreff: String, markiert: Bool)
    case suche(kontoId: String)
    case einstellungen
    /// Ein Konto bearbeiten oder entfernen, samt Signatur.
    case konto(kontoId: String)
    /// Ein weiteres Konto einrichten.
    case einrichten
    /// Senders whose images load without asking.
    case imageApprovals
    /// The assistant's source and the accounts it may read.
    case assistant
}

/// Womit die Schreibmaske beginnt. Sie liegt als Blatt über allem.
enum Schreibauftrag: Hashable, Identifiable {
    /// Neu, Antwort oder Weiterleitung — vorbelegt vom Kern (`schreibvorlage`).
    /// `suggested`: a reply by the assistant to start with.
    case vorlage(kontoId: String, art: ComposeKind, bezugNachrichtId: String?, suggested: SuggestedReply? = nil)
    /// Ein Entwurf zum Weiterschreiben (`entwurfOeffnen`).
    case entwurf(ordnerId: String, schluessel: String)

    var id: Self { self }
}
