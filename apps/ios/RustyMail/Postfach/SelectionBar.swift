import SwiftUI
@preconcurrency import RustyMailKern

/// What can happen to several conversations at once.
enum SelectionAction {
    case archive, delete
    case move(String)
    case snooze(Int64)
    case read(Bool)
    case flag(Bool)
}

/// Which conversations are chosen, and whether the list is choosing at all.
struct RowSelection: Equatable {
    /// “Auswählen” begins with nothing chosen, a tap on a circle with that row.
    var active = false
    var ids: Set<String> = []

    /// Choosing begins with the first row and ends when the last one is taken
    /// back, as on Android.
    mutating func toggle(_ id: String) {
        if ids.remove(id) == nil { ids.insert(id) }
        active = !ids.isEmpty
    }
}

/// “3 ausgewählt”, the title while choosing.
func selectionTitle(_ count: Int) -> String {
    count == 0 ? T.select : T.selectedCount(count)
}

/// The bar at the bottom while conversations are chosen: the two frequent
/// actions as buttons, moving as a menu of folders, the rest under “Mehr”.
/// Nothing chosen: all of it greyed out.
struct SelectionBar: View {
    let count: Int
    let targets: [FilingPlace]
    /// “Als Spam” only when the account has such a folder.
    let spam: FolderInfo?
    /// Decides between “gelesen” and “ungelesen”, “Markieren” and “Markierung entfernen”.
    let anyUnread: Bool
    let anyUnflagged: Bool
    let act: (SelectionAction) -> Void
    let pickDay: () -> Void

    var body: some View {
        HStack {
            Button(T.archive, systemImage: "archivebox") { act(.archive) }
                .accessibilityIdentifier("auswahlArchivieren")
            Spacer()
            Menu(T.move, systemImage: "folder") {
                ForEach(targets) { target in
                    Button(target.path) { act(.move(target.id)) }
                }
            }
            .accessibilityIdentifier("auswahlVerschieben")
            Spacer()
            Menu(T.more, systemImage: "ellipsis.circle") {
                Button(anyUnread ? T.markRead : T.markUnread,
                       systemImage: anyUnread ? "envelope.open" : "envelope.badge") {
                    act(.read(anyUnread))
                }
                Button(anyUnflagged ? T.flag : T.unflag,
                       systemImage: anyUnflagged ? "star" : "star.slash") {
                    act(.flag(anyUnflagged))
                }
                Menu(T.snooze, systemImage: "alarm") {
                    SchlummerKnoepfe { until in act(.snooze(until)) } datumWaehlen: { pickDay() }
                }
                if let spam {
                    Button(T.markSpam, systemImage: "xmark.bin") { act(.move(spam.id)) }
                }
            }
            .accessibilityIdentifier("auswahlMehr")
            Spacer()
            Button(T.delete, systemImage: "trash", role: .destructive) { act(.delete) }
                .accessibilityIdentifier("auswahlLoeschen")
        }
        .disabled(count == 0)
    }
}
