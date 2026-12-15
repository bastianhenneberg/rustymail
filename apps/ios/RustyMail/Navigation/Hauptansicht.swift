import SwiftUI
@preconcurrency import RustyMailKern

/// Der Stapel der Bildschirme: Start, erste Einrichtung oder das Postfach, und
/// darüber, was geöffnet wurde. Die Schreibmaske liegt als Blatt darüber, die
/// Leiste unten über allem.
struct Hauptansicht: View {
    /// Einmal je Prozess — nicht bei jedem Neuaufbau der Ansicht.
    private static let geteilt = Umgebung.geraet()
    private var umgebung: Umgebung { Self.geteilt }
    @State private var app: AppModell?
    @Environment(\.scenePhase) private var phase

    var body: some View {
        Group {
            if let app {
                Stapel(umgebung: umgebung, app: app)
            } else {
                ProgressView()
            }
        }
        .preferredColorScheme(umgebung.darstellung.modus.farbschema)
        .task {
            if app == nil {
                let neu = AppModell(quelle: umgebung.quelle)
                app = neu
                await neu.starten()
                umgebung.sucheNachtragen()
            }
        }
        .onChange(of: phase, initial: true) { _, neu in
            // Vorn: beobachten. Hinten: die Verbindungen schliessen.
            switch neu {
            case .active: umgebung.wache.vordergrund()
            case .background: umgebung.wache.hintergrund()
            default: break
            }
        }
    }
}

private struct Stapel: View {
    let umgebung: Umgebung
    @Bindable var app: AppModell

    var body: some View {
        NavigationStack(path: $app.pfad) {
            Group {
                switch app.wurzel {
                case .start:
                    Start(app: app)
                case .einrichten:
                    EinrichtenBildschirm(quelle: umgebung.quelle) {
                        umgebung.wache.kontenGeaendert()
                        app.eingerichtet()
                    }
                case .postfach:
                    PostfachBildschirm(umgebung: umgebung)
                }
            }
            .navigationDestination(for: Route.self) { route in
                ziel(route)
            }
        }
        .sheet(item: $app.schreiben) { auftrag in
            SchreibenBildschirm(umgebung: umgebung, auftrag: auftrag)
        }
        .overlay(alignment: .bottom) {
            Leistenansicht(leiste: umgebung.leiste)
        }
        .environment(app)
    }

    @ViewBuilder
    private func ziel(_ route: Route) -> some View {
        switch route {
        case let .gespraech(ordnerId, threadId, betreff, markiert):
            GespraechBildschirm(umgebung: umgebung, ordnerId: ordnerId, threadId: threadId, betreff: betreff, markiert: markiert)
        case let .suche(kontoId):
            SucheBildschirm(quelle: umgebung.quelle, kontoId: kontoId)
        case let .original(ordnerId, threadId, nachrichtId, betreff):
            OriginalBildschirm(quelle: umgebung.quelle, ordnerId: ordnerId, threadId: threadId, nachrichtId: nachrichtId, betreff: betreff)
        case .einstellungen:
            EinstellungenBildschirm(umgebung: umgebung)
        case let .konto(kontoId):
            KontoBildschirm(umgebung: umgebung, kontoId: kontoId)
        case .einrichten:
            EinrichtenBildschirm(quelle: umgebung.quelle) {
                umgebung.wache.kontenGeaendert()
                app.zurueck()
            }
        }
    }
}

/// Solange der Kern öffnet — oder warum er es nicht tat.
private struct Start: View {
    let app: AppModell

    var body: some View {
        VStack(spacing: 16) {
            if let fehler = app.startFehler {
                Text(fehler).multilineTextAlignment(.center)
                Button("Noch einmal") { Task { await app.starten() } }
                    .buttonStyle(.borderedProminent)
            } else {
                ProgressView()
            }
        }
        .padding(32)
    }
}

/// Die Leiste unten: ein Satz, und wo es geht „Rückgängig“.
private struct Leistenansicht: View {
    let leiste: Leiste

    var body: some View {
        if let eintrag = leiste.eintrag {
            HStack(spacing: 12) {
                Text(eintrag.text)
                    .font(.subheadline)
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityIdentifier("leistenText")
                if eintrag.verschiebung != nil {
                    Button("Rückgängig") { Task { await leiste.rueckgaengig() } }
                        .font(.subheadline.bold())
                        .foregroundStyle(.yellow)
                        .accessibilityIdentifier("rueckgaengig")
                } else {
                    Button("Schließen", systemImage: "xmark") { leiste.schliessen() }
                        .labelStyle(.iconOnly)
                        .foregroundStyle(.white)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .background(Color(white: 0.15), in: RoundedRectangle(cornerRadius: 12))
            .padding(.horizontal, 12)
            .padding(.bottom, 56)
            .transition(.move(edge: .bottom).combined(with: .opacity))
            .id(eintrag.id)
        }
    }
}
