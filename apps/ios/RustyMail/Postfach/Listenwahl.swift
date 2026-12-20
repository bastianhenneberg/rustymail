@preconcurrency import RustyMailKern

// Wie Filter und Sortierung der Mailliste heissen — wie auf dem Desktop und unter Android.

func filterName(_ filter: Listenfilter) -> String {
    switch filter {
    case .alle: "Alle"
    case .ungelesen: "Ungelesen"
    case .markiert: "Markiert"
    case .mitAnhang: "Mit Anhang"
    }
}

func sortierungName(_ sortierung: Sortierung) -> String {
    switch sortierung {
    case .neuesteZuerst: "Neueste zuerst"
    case .aeltesteZuerst: "Älteste zuerst"
    case .absender: "Absender A–Z"
    }
}

/// Was dasteht, wenn die Liste leer ist.
func leerHinweis(filter: Listenfilter, ordner: String?) -> String {
    let ordner = ordner ?? "diesem Ordner"
    return switch filter {
    case .alle: "Keine Gespräche"
    case .ungelesen: "Keine ungelesenen Mails in \(ordner)"
    case .markiert: "Keine markierten Mails in \(ordner)"
    case .mitAnhang: "Keine Mails mit Anhang in \(ordner)"
    }
}
