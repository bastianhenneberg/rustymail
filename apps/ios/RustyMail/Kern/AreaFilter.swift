import Foundation
@preconcurrency import RustyMailKern

/// Whose accounts the mailbox shows, as on the desktop (#12120). The raw value
/// is the word in the file.
enum AreaFilter: String, CaseIterable, Sendable {
    case all, `private`, business

    var name: String {
        switch self {
        case .all: T.areaAll
        case .private: T.areaPrivate
        case .business: T.areaBusiness
        }
    }

    func shows(_ account: AccountInfo) -> Bool {
        switch self {
        case .all: true
        case .private: account.area == .private
        case .business: account.area == .business
        }
    }
}

/// The chosen area, for this device only: a small file next to `darstellung`.
/// Without it, or with an unknown word, everything is shown: nothing may
/// vanish by itself.
@MainActor
final class AreaFilterChoice {
    private(set) var filter: AreaFilter
    private let file: URL

    /// `folder` is where `darstellung` lies.
    init(folder: URL) {
        file = folder.appending(path: "area")
        filter = ReadingPreferences.firstLine(file).flatMap(AreaFilter.init(rawValue:)) ?? .all
    }

    func set(_ new: AreaFilter) {
        filter = new
        ReadingPreferences.write(new.rawValue, file)
    }
}
