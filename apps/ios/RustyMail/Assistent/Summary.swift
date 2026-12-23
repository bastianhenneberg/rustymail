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
        case running(who: String, ollama: Bool)
        case done(text: String, origin: String)
        case trouble(AssistantNotice)
    }

    private let quelle: any KernQuelle
    private let ordnerId: String
    private let threadId: String
    private(set) var state = Phase.unavailable
    private var source: AssistantSource = .off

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
                switch situation.summary {
                case let .summary(text)?:
                    state = .done(text: text, origin: origin(source) ?? "")
                case let .coreError(meldung)?:
                    state = .trouble(.failed(meldung, settings: false))
                case .running?:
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
        if case .ollama = source { .running(who: who(source), ollama: true) } else { .running(who: who(source), ollama: false) }
    }

    func summarize() async {
        guard !running else { return }
        state = runningState
        do {
            let text = try await quelle.kern().assistentZusammenfassen(ordnerId: ordnerId, threadId: threadId)
            state = .done(text: text, origin: origin(source) ?? "")
        } catch {
            state = .trouble(AssistantNotice(error))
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
        case let .running(who, ollama):
            AssistantCard { AssistantRunning(sentence: runningSentence(who: who, ollama: ollama)) }
                .accessibilityIdentifier("zusammenfassungLaeuft")
        case let .done(text, origin):
            AssistantCard {
                VStack(alignment: .leading, spacing: 8) {
                    AssistantCardHead(name: T.summary, origin: origin, close: close)
                    Text(text)
                        .foregroundStyle(farben.text)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("zusammenfassung")
        case let .trouble(notice):
            AssistantNoticeCard(notice: notice, openSettings: openSettings, close: close)
        }
    }

    private func close() {
        Task { await model.close() }
    }
}
