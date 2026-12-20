import SwiftUI

/// Eine Wahl, die ein Tipp zurücknimmt.
struct Listenchip: View {
    let text: String
    /// Was der Tipp bewirkt, für VoiceOver.
    let wirkung: String
    let zuruecknehmen: () -> Void
    @Environment(\.farben) private var farben

    var body: some View {
        Button(action: zuruecknehmen) {
            HStack(spacing: 6) {
                Text(text)
                Image(systemName: "xmark").imageScale(.small)
            }
            .font(.subheadline.weight(.medium))
            .foregroundStyle(farben.text)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(.tint.opacity(0.25), in: .capsule)
            // Gezeichnet schmal, getroffen auf 44 Punkten.
            .frame(minHeight: 44)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(text), \(wirkung)")
        .accessibilityInputLabels([text])
    }
}
