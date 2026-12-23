@preconcurrency import RustyMailKern

// Wie Filter und Sortierung der Mailliste heissen — wie auf dem Desktop und unter Android.

func filterName(_ filter: ListFilter) -> String {
    switch filter {
    case .all: T.filterAll
    case .unread: T.filterUnread
    case .flagged: T.filterFlagged
    case .withAttachment: T.filterWithAttachment
    }
}

func sortierungName(_ sortierung: RustyMailKern.SortOrder) -> String {
    switch sortierung {
    case .newestFirst: T.sortNewestFirst
    case .oldestFirst: T.sortOldestFirst
    case .sender: T.sortSender
    }
}

/// Was dasteht, wenn die Liste leer ist.
func leerHinweis(filter: ListFilter, ordner: String?) -> String {
    let ordner = ordner ?? T.thisFolder
    return switch filter {
    case .all: T.noConversations
    case .unread: T.noUnreadIn(ordner)
    case .flagged: T.noFlaggedIn(ordner)
    case .withAttachment: T.noAttachmentsIn(ordner)
    }
}
