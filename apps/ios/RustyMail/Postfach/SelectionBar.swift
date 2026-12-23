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

/// “3 ausgewählt”, the title while choosing.
func selectionTitle(_ count: Int) -> String {
    count == 0 ? "Auswählen" : "\(count) ausgewählt"
}

/// The bar at the bottom while conversations are chosen: the two frequent
/// actions as buttons, moving as a menu of folders, the rest under “Mehr”.
/// Nothing chosen: all of it greyed out.
struct SelectionBar: View {
    let count: Int
    let targets: [OrdnerAnsicht]
    /// “Als Spam” only when the account has such a folder.
    let spam: OrdnerAnsicht?
    /// Decides between “gelesen” and “ungelesen”, “Markieren” and “Markierung entfernen”.
    let anyUnread: Bool
    let anyUnflagged: Bool
    let act: (SelectionAction) -> Void
    let pickDay: () -> Void

    var body: some View {
        HStack {
            Button("Archivieren", systemImage: "archivebox") { act(.archive) }
                .accessibilityIdentifier("auswahlArchivieren")
            Spacer()
            Menu("Verschieben", systemImage: "folder") {
                ForEach(targets, id: \.id) { target in
                    Button(target.beschriftung) { act(.move(target.id)) }
                }
            }
            .accessibilityIdentifier("auswahlVerschieben")
            Spacer()
            Menu("Mehr", systemImage: "ellipsis.circle") {
                Button(anyUnread ? "Als gelesen markieren" : "Als ungelesen markieren",
                       systemImage: anyUnread ? "envelope.open" : "envelope.badge") {
                    act(.read(anyUnread))
                }
                Button(anyUnflagged ? "Markieren" : "Markierung entfernen",
                       systemImage: anyUnflagged ? "star" : "star.slash") {
                    act(.flag(anyUnflagged))
                }
                Menu("Schlummern", systemImage: "alarm") {
                    SchlummerKnoepfe { until in act(.snooze(until)) } datumWaehlen: { pickDay() }
                }
                if let spam {
                    Button("Als Spam", systemImage: "xmark.bin") { act(.move(spam.id)) }
                }
            }
            .accessibilityIdentifier("auswahlMehr")
            Spacer()
            Button("Löschen", systemImage: "trash", role: .destructive) { act(.delete) }
                .accessibilityIdentifier("auswahlLoeschen")
        }
        .disabled(count == 0)
    }
}
