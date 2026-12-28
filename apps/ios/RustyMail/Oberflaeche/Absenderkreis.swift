import SwiftUI
@preconcurrency import RustyMailKern

/// Der Kreis vor einer Mailzeile: die Initialen des Absenders. Initialen und
/// Farbe rechnet der Kern; ohne Bild steht eine Person darin.
///
/// Für VoiceOver unsichtbar: Der Name steht daneben, „LS“ davor wäre nur im Weg.
struct Absenderkreis: View {
    let bild: SenderAvatar?
    /// Smaller in the timeline of a conversation than in the list.
    var diameter: CGFloat = Self.breite
    /// Chosen in the list: a check mark instead of the initials.
    var chosen = false
    @Environment(\.farben) private var farben

    var body: some View {
        ZStack {
            if chosen {
                Circle().fill(.tint)
                // The ground of the list: legible on blue as on honey, light and dark.
                Image(systemName: "checkmark")
                    .font(.system(size: diameter * 0.45, weight: .semibold))
                    .foregroundStyle(farben.grund ?? Color(uiColor: .systemBackground))
            } else if let bild {
                Circle().fill(Color(rgb: bild.color))
                // Feste Grösse: Der Kreis wächst nicht mit der Schrift des Systems.
                Text(bild.initials)
                    .font(.system(size: diameter * 0.4, weight: .medium))
                    .foregroundStyle(Color(rgb: bild.font))
                    .lineLimit(1)
            } else {
                Circle().fill(.quaternary)
                Image(systemName: "person.fill")
                    .font(.system(size: diameter * 0.45))
                    .foregroundStyle(.secondary)
            }
        }
        .frame(width: diameter, height: diameter)
        .accessibilityHidden(true)
    }

    static let breite: CGFloat = 40
}

extension Color {
    /// 0xRRGGBB, wie der Kern Farben nennt.
    init(rgb: UInt32) {
        self.init(
            .sRGB,
            red: Double((rgb >> 16) & 0xFF) / 255,
            green: Double((rgb >> 8) & 0xFF) / 255,
            blue: Double(rgb & 0xFF) / 255
        )
    }
}
