import SwiftUI

/// Die Weckzeiten fürs Schlummern, als Knöpfe für ein Menü. Gerechnet, wenn
/// das Menü aufgeht — ein Bildschirm steht auch über Nacht.
struct SchlummerKnoepfe: View {
    let waehlen: (Int64) -> Void
    let datumWaehlen: () -> Void

    var body: some View {
        ForEach(vorschlaege(jetzt: .now), id: \.bis) { vorschlag in
            Button("\(vorschlag.name) · \(vorschlag.wann)") { waehlen(vorschlag.bis) }
        }
        Divider()
        Button("Datum wählen …", systemImage: "calendar", action: datumWaehlen)
    }
}

/// Ein frei gewählter Tag; geweckt wird um 08:00, wie auf dem Desktop.
struct SchlummerBlatt: View {
    let waehlen: (Int64) -> Void
    @Environment(\.dismiss) private var schliessen
    @State private var tag = Calendar.current.date(byAdding: .day, value: 1, to: .now) ?? .now

    var body: some View {
        NavigationStack {
            DatePicker("Tag", selection: $tag, in: Date.now..., displayedComponents: .date)
                .datePickerStyle(.graphical)
                .padding()
                .navigationTitle("Schlummern bis")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Abbrechen") { schliessen() }
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Schlummern") {
                            schliessen()
                            waehlen(amTagFrueh(tag))
                        }
                    }
                }
        }
        .presentationDetents([.medium, .large])
    }
}
