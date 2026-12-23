import SwiftUI
@preconcurrency import RustyMailKern

/// “Zusammenfassen” in a conversation, as on the desktop: asked only on a
/// tap, only for an account that consented — otherwise a hint with the way
/// into the settings, and nothing goes out. A summary is a suggestion, marked
/// as such with its source, closable, and kept only in memory (by the core).
@MainActor
@Observable
final class SummaryModel {
    enum Phase: Equatable {
        /// No source chosen: no button, no card.
        case unavailable
        case idle
        case running(origin: String, ollama: Bool)
        case done(text: String, origin: String)
        /// Not an error but a setting: the account has not consented.
        case hint(String)
        case failed(String, settings: Bool)
    }

    private let quelle: any KernQuelle
    private let ordnerId: String
    private let threadId: String
    private(set) var state = Phase.unavailable
    private var source: Assistentquelle = .aus

    init(quelle: any KernQuelle, ordnerId: String, threadId: String) {
        self.quelle = quelle
        self.ordnerId = ordnerId
        self.threadId = threadId
    }

    var available: Bool { state != .unavailable }
    var running: Bool { if case .running = state { true } else { false } }

    /// On opening: the source, and what the core still holds for this
    /// conversation. A summary that is still running is waited for.
    func load() async {
        do {
            let kern = try await quelle.kern()
            source = try await kern.assistentEinstellung()
            guard origin(source) != nil else {
                state = .unavailable
                return
            }
            state = .idle
            while true {
                let situation = try await kern.assistentLage(ordnerId: ordnerId, threadId: threadId)
                switch situation.zusammenfassung {
                case let .zusammenfassung(text)?:
                    state = .done(text: text, origin: origin(source) ?? "")
                case let .fehler(meldung)?:
                    state = .failed(meldung, settings: false)
                case .laeuft?:
                    state = runningState
                    try await Task.sleep(for: .seconds(1))
                    continue
                default:
                    break
                }
                return
            }
        } catch is CancellationError {
            return
        } catch {
            // Without a readable setting there is no assistant here.
            state = .unavailable
        }
    }

    private var runningState: Phase {
        if case .ollama = source { .running(origin: origin(source) ?? "", ollama: true) } else { .running(origin: origin(source) ?? "", ollama: false) }
    }

    func summarize() async {
        guard !running else { return }
        state = runningState
        do {
            let text = try await quelle.kern().assistentZusammenfassen(ordnerId: ordnerId, threadId: threadId)
            state = .done(text: text, origin: origin(source) ?? "")
        } catch let error as Assistentfehler {
            if case .KeineEinwilligung = error {
                // The core's sentence, and what the person wants to know next.
                state = .hint(assistantMessage(error) + " Es wurde nichts verschickt.")
            } else {
                state = .failed(assistantMessage(error), settings: settingsHelp(error))
            }
        } catch {
            state = .failed(alsMeldung(error), settings: false)
        }
    }

    /// Closing forgets it, here and in the core.
    func close() async {
        state = .idle
        try? await quelle.kern().assistentLageVergessen(ordnerId: ordnerId, threadId: threadId)
    }
}

/// The card at the top of the conversation, above the timeline, not a link on it.
struct SummaryCard: View {
    let model: SummaryModel
    let openSettings: () -> Void
    @Environment(\.farben) private var farben

    var body: some View {
        switch model.state {
        case .unavailable, .idle:
            EmptyView()
        case let .running(origin, ollama):
            card(border: farben.linie) {
                HStack(alignment: .top, spacing: 10) {
                    ProgressView()
                    Text(runningSentence(origin: origin, ollama: ollama))
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .accessibilityIdentifier("zusammenfassungLaeuft")
        case let .done(text, origin):
            card(border: farben.linie) {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Image(systemName: "sparkles").foregroundStyle(.secondary)
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Zusammenfassung").font(.subheadline.weight(.semibold))
                            Text("Vorschlag \(origin) · bitte prüfen")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        Spacer(minLength: 8)
                        closeButton
                    }
                    Text(summaryText(text))
                        .foregroundStyle(farben.text)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .accessibilityIdentifier("zusammenfassung")
        case let .hint(text):
            message(text, symbol: "info.circle", tint: .secondary, border: farben.linie, settings: true)
        case let .failed(text, settings):
            message(text, symbol: "xmark.circle", tint: farben.fehler, border: farben.fehler.opacity(0.5), settings: settings)
        }
    }

    private var closeButton: some View {
        Button("Schließen", systemImage: "xmark") { Task { await model.close() } }
            .labelStyle(.iconOnly)
            .font(.footnote.weight(.semibold))
            .foregroundStyle(.secondary)
            .accessibilityIdentifier("zusammenfassungSchliessen")
    }

    private func message(_ text: String, symbol: String, tint: Color, border: Color?, settings: Bool) -> some View {
        card(border: border) {
            HStack(alignment: .top, spacing: 8) {
                Image(systemName: symbol).foregroundStyle(tint)
                VStack(alignment: .leading, spacing: 8) {
                    Text(text)
                        .font(.subheadline)
                        .foregroundStyle(farben.text)
                        .fixedSize(horizontal: false, vertical: true)
                    if settings {
                        Button("Einstellungen → Assistent", action: openSettings)
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                            .accessibilityIdentifier("zuAssistent")
                    }
                }
                Spacer(minLength: 8)
                closeButton
            }
        }
        // A container of its own, so the button inside keeps its identifier.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("zusammenfassungHinweis")
    }

    private func card<Content: View>(border: Color?, @ViewBuilder content: () -> Content) -> some View {
        content()
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(farben.flaeche, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(border ?? Color(uiColor: .separator)))
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
    }
}

/// The model's answer as it reads: models write inline Markdown (`**bold**`),
/// which would otherwise stand there as stars. Only inline marks, line breaks
/// kept; links stay plain text (they are not tappable here); anything that does
/// not parse is shown as it came.
func summaryText(_ text: String) -> AttributedString {
    var shown = (try? AttributedString(
        markdown: text,
        options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)
    )) ?? AttributedString(text)
    for run in shown.runs where run.link != nil {
        shown[run.range].link = nil
    }
    return shown
}
