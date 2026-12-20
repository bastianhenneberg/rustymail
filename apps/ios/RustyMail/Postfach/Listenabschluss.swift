import SwiftUI

/// Die Zeile nach der letzten Mail. Kommt sie in Sicht, geht es weiter: erst
/// seitenweise aus dem eigenen Bestand, dann vom Server (#11675).
struct Listenabschluss: View {
    let modell: PostfachModell
    @Environment(\.farben) private var farben

    /// Ändert sich etwas davon, während die Zeile in Sicht ist, wird neu
    /// gefragt. Nur beim Erscheinen zu fragen genügt nicht: Beim schnellen
    /// Wischen bleibt sie womöglich in Sicht, während die Seite davor kommt,
    /// und die Liste stünde (so unter Android gefunden, #11666).
    private struct Ausloeser: Equatable {
        let zeilen: Int
        let marke: String?
        let nachschub: Nachschub
    }

    var body: some View {
        if let ende = modell.listenende {
            VStack(spacing: 4) {
                Nachholstand(ende: ende) { Task { await modell.aeltereHolen() } }
            }
            .multilineTextAlignment(.center)
            // Immer so hoch wie ein Fehler mit Knopf: Wüchse die Zeile erst,
            // wenn das Holen scheitert, läge der Knopf unter der unteren Leiste.
            .frame(maxWidth: .infinity, minHeight: 84)
            .listRowSeparator(.hidden)
            .durchsichtigeZeile(farben.grund)
            .task(id: Ausloeser(zeilen: modell.zeilen.count, marke: modell.weitereMarke, nachschub: modell.nachschub)) {
                // Neue Zeilen schieben diese erst im nächsten Bild hinaus, und
                // das bricht die Aufgabe ab. Ohne die Pause holte jede Seite
                // gleich noch eine.
                do { try await Task.sleep(for: .milliseconds(50)) } catch { return }
                // In eigener Aufgabe: Was unterwegs ist, kommt auch an, wenn
                // die Zeile inzwischen hinausrollt.
                Task { await modell.mehr() }
            }
        }
    }
}
