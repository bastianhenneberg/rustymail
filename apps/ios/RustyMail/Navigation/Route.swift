@preconcurrency import RustyMailKern

/// Ein Bildschirm im Stapel über dem Postfach. Kein Geheimnis darin.
enum Route: Hashable {
    case gespraech(ordnerId: String, threadId: String, betreff: String, markiert: Bool)
    case suche(kontoId: String)
    /// Eine HTML-Mail so, wie der Absender sie gemeint hat.
    case original(ordnerId: String, threadId: String, nachrichtId: String, betreff: String)
    case einstellungen
    /// Ein Konto bearbeiten oder entfernen, samt Signatur.
    case konto(kontoId: String)
    /// Ein weiteres Konto einrichten.
    case einrichten
}

/// Womit die Schreibmaske beginnt. Sie liegt als Blatt über allem.
enum Schreibauftrag: Hashable, Identifiable {
    /// Neu, Antwort oder Weiterleitung — vorbelegt vom Kern (`schreibvorlage`).
    case vorlage(kontoId: String, art: Schreibart, bezugNachrichtId: String?)
    /// Ein Entwurf zum Weiterschreiben (`entwurfOeffnen`).
    case entwurf(ordnerId: String, schluessel: String)

    var id: Self { self }
}
