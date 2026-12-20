import SwiftUI
@preconcurrency import RustyMailKern

/// Über der Liste, jeweils mit X: der aktive Filter und eine Sortierung, die
/// von „Neueste zuerst“ abweicht — wer die Wahl vergessen hat, hält die Liste
/// sonst für falsch sortiert. Darunter, was die Liste nicht wissen kann.
struct Filterleiste: View {
    let modell: PostfachModell
    @Environment(\.farben) private var farben

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            // Nebeneinander, bei grosser Schrift untereinander.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { chips }
                VStack(alignment: .leading, spacing: 8) { chips }
            }
            if let stand = modell.nachholhinweis {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 12) { hinweis(stand) }
                    VStack(alignment: .leading, spacing: 0) { hinweis(stand) }
                }
            }
        }
        // Auch der Knopf, wenn er bei grosser Schrift umbricht.
        .multilineTextAlignment(.leading)
        .padding(.horizontal, 16)
        .padding(.bottom, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        // Deckend: Die Zeilen rollen darunter durch.
        .background(farben.grund ?? Color(uiColor: .systemBackground))
    }

    @ViewBuilder private func hinweis(_ stand: Listenende) -> some View {
        if stand == .knopf {
            Text("Nur Mails auf diesem Gerät.")
                .font(.footnote)
                .foregroundStyle(farben.gedaempft)
        }
        Nachholstand(ende: stand) { Task { await modell.aeltereHolen() } }
    }

    @ViewBuilder private var chips: some View {
        if modell.filter != .alle {
            Listenchip(text: filterName(modell.filter), wirkung: "Filter aufheben") {
                Task { await modell.filtern(.alle) }
            }
            .accessibilityIdentifier("filterChip")
        }
        if modell.sortierung != .neuesteZuerst {
            Listenchip(text: sortierungName(modell.sortierung), wirkung: "Wieder neueste zuerst") {
                Task { await modell.sortieren(.neuesteZuerst) }
            }
            .accessibilityIdentifier("sortierChip")
        }
    }
}
