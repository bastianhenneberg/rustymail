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
                Bildschirme(umgebung: umgebung, app: app)
            } else {
                ProgressView()
            }
        }
        .tint(umgebung.darstellung.schema.farben.akzent)
        .environment(\.farben, umgebung.darstellung.schema.farben)
        .preferredColorScheme(umgebung.darstellung.modus.farbschema)
        .task {
            if app == nil {
                let neu = AppModell(quelle: umgebung.quelle)
                app = neu
                await neu.starten()
                umgebung.sucheNachtragen()
            }
        }
        .task { await umgebung.gesendet.hoeren(umgebung.ereignisse.strom()) }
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

private struct Bildschirme: View {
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
        case .einstellungen:
            EinstellungenBildschirm(umgebung: umgebung)
        case let .konto(kontoId):
            KontoBildschirm(umgebung: umgebung, kontoId: kontoId)
        case .einrichten:
            EinrichtenBildschirm(quelle: umgebung.quelle) {
                umgebung.wache.kontenGeaendert()
                app.zurueck()
            }
        case .imageApprovals:
            ImageApprovalsScreen(umgebung: umgebung)
        case .assistant:
            AssistantSettingsScreen(umgebung: umgebung)
        }
    }
}

/// Solange der Kern öffnet — oder warum er es nicht tat.
private struct Start: View {
    @Environment(\.farben) private var farben
    let app: AppModell

    var body: some View {
        VStack(spacing: 16) {
            if let fehler = app.startFehler {
                Text(fehler).multilineTextAlignment(.center)
                Button(T.onceMore) { Task { await app.starten() } }
                    .buttonStyle(.borderedProminent)
                    .tint(farben.hauptknopf)
                    .foregroundStyle(farben.aufHauptknopf)
            } else {
                ProgressView()
            }
        }
        .padding(32)
    }
}

/// Die Leiste unten: ein Satz, und wo es geht „Rückgängig“.
private struct Leistenansicht: View {
    @Environment(\.farben) private var farben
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
                    Button(T.undo) { Task { await leiste.rueckgaengig() } }
                        .font(.subheadline.bold())
                        .foregroundStyle(farben.rueckgaengig)
                        .accessibilityIdentifier("rueckgaengig")
                } else if eintrag.refused != nil {
                    Button(T.retry) { Task { await leiste.retryMove() } }
                        .font(.subheadline.bold())
                        .foregroundStyle(farben.rueckgaengig)
                        .accessibilityIdentifier("retryMove")
                }
                if eintrag.verschiebung == nil {
                    Button(T.close, systemImage: "xmark") { leiste.schliessen() }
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
