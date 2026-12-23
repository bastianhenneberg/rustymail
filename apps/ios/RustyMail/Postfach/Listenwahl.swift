@preconcurrency import RustyMailKern

// Wie Filter und Sortierung der Mailliste heissen — wie auf dem Desktop und unter Android.

func filterName(_ filter: ListFilter) -> String {
    switch filter {
    case .all: "Alle"
    case .unread: "Ungelesen"
    case .flagged: "Markiert"
    case .withAttachment: "Mit Anhang"
    }
}

func sortierungName(_ sortierung: RustyMailKern.SortOrder) -> String {
    switch sortierung {
    case .newestFirst: "Neueste zuerst"
    case .oldestFirst: "Älteste zuerst"
    case .sender: "Absender A–Z"
    }
}

/// Was dasteht, wenn die Liste leer ist.
func leerHinweis(filter: ListFilter, ordner: String?) -> String {
    let ordner = ordner ?? "diesem Ordner"
    return switch filter {
    case .all: "Keine Gespräche"
    case .unread: "Keine ungelesenen Mails in \(ordner)"
    case .flagged: "Keine markierten Mails in \(ordner)"
    case .withAttachment: "Keine Mails mit Anhang in \(ordner)"
    }
}
