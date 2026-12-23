import SwiftUI
@preconcurrency import RustyMailKern

/// Filtern und sortieren (#11672): ein Menü in der Navigationsleiste. Sein
/// Symbol ist gefüllt, solange eines von beiden nicht die Vorgabe ist.
struct Listenmenue: View {
    let modell: PostfachModell

    var body: some View {
        Menu("Filtern und sortieren", systemImage: symbol) {
            // Schalter statt `Picker`: Neben dem zeigt das Menü die Überschriften nicht.
            Section("Anzeigen") {
                ForEach([ListFilter.all, .unread, .flagged, .withAttachment], id: \.self) { filter in
                    Toggle(filterName(filter), isOn: gewaehlt(filter))
                }
            }
            Section("Sortieren (dieser Ordner)") {
                ForEach([RustyMailKern.SortOrder.newestFirst, .oldestFirst, .sender], id: \.self) { sortierung in
                    Toggle(sortierungName(sortierung), isOn: gewaehlt(sortierung))
                }
            }
        }
        // Immer in der Folge, in der es hier steht, auch wenn es nach oben aufginge.
        .menuOrder(.fixed)
        .accessibilityIdentifier("listenmenue")
    }

    private var symbol: String {
        modell.listeInVorgabe ? "line.3.horizontal.decrease" : "line.3.horizontal.decrease.circle.fill"
    }

    private func gewaehlt(_ filter: ListFilter) -> Binding<Bool> {
        Binding(get: { modell.filter == filter }, set: { _ in Task { await modell.filtern(filter) } })
    }

    private func gewaehlt(_ sortierung: RustyMailKern.SortOrder) -> Binding<Bool> {
        Binding(get: { modell.sortierung == sortierung }, set: { _ in Task { await modell.sortieren(sortierung) } })
    }
}
