import SwiftUI
@preconcurrency import RustyMailKern

/// A conversation, as the assistant keys its suggestions.
struct ConversationPlace: Hashable {
    let folderId: String
    let threadId: String
}

/// A reply to the message `answered`. It becomes a draft when it opens.
struct SuggestedReply: Hashable {
    let text: String
    let origin: String
    let answered: String
}

/// A suggested reply in its card. While a revision runs (`revising`: who is
/// doing what) or has failed (`problem`) the text stays.
struct ReplyRound: Equatable {
    var reply: SuggestedReply
    /// What is worked into the text, oldest first.
    var instructions: [String] = []
    var revising: String?
    var problem: AssistantNotice?
}

/// What a conversation shows of a suggested reply or folder.
enum Suggestion: Equatable {
    /// Who is doing what.
    case running(String)
    case reply(ReplyRound)
    /// `name` is the folder's whole path.
    case folder(id: String, name: String, origin: String)
    case noFolder(origin: String)
    case trouble(AssistantNotice)
}

struct ConversationSuggestions: Equatable {
    var reply: Suggestion?
    var folder: Suggestion?
}

/// „Antwort vorschlagen“ and „Ordner vorschlagen“, as on the desktop (A1, A2).
/// Lives as long as the app, not the screen: who leaves the conversation finds
/// the card there on coming back. Only the core's memory and this one hold it.
///
/// Nothing here sends or moves; `AssistantCallSitesTests` holds that fast.
@MainActor
@Observable
final class Suggestions {
    private(set) var shown: [ConversationPlace: ConversationSuggestions] = [:]

    private let quelle: any KernQuelle
    @ObservationIgnored private var replyTasks: [ConversationPlace: Task<Void, Never>] = [:]
    @ObservationIgnored private var folderTasks: [ConversationPlace: Task<Void, Never>] = [:]

    init(quelle: any KernQuelle) {
        self.quelle = quelle
    }

    /// Asks for a reply to `answered`, the same message „Antworten“ means
    /// (`antwortziel`). The core hands the model the conversation only up to
    /// there, so newer mail does not change the answer. The card shows it, to be
    /// revised (`reviseReply`) or opened (`openReply`).
    @discardableResult
    func suggestReply(_ place: ConversationPlace, answered: String) -> Task<Void, Never> {
        replyTasks[place]?.cancel()
        let task = Task {
            let result = await ask(place, \.reply, T.suggestingReply) { kern, origin in
                let text = try await kern.assistentAntwortVorschlagen(ordnerId: place.folderId, threadId: place.threadId, nachrichtId: answered)
                return .reply(ReplyRound(reply: SuggestedReply(text: text, origin: origin, answered: answered)))
            }
            // Closed or asked again while running: the answer is dropped.
            guard !Task.isCancelled else { return }
            change(place) { $0.reply = result }
        }
        replyTasks[place] = task
        return task
    }

    /// „Als Antwort öffnen“: opens the waiting reply.
    func openReply(_ place: ConversationPlace, open: (SuggestedReply) -> Void) {
        guard case let .reply(round)? = shown[place]?.reply, round.revising == nil else { return }
        closeReply(place)
        open(round.reply)
    }

    /// „Ändern“: the model gets the text so far and every instruction of this
    /// round. The old text stays until a new one is there.
    @discardableResult
    func reviseReply(_ place: ConversationPlace, _ instruction: String) -> Task<Void, Never>? {
        let new = instruction.trimmingCharacters(in: .whitespacesAndNewlines)
        guard case let .reply(before)? = shown[place]?.reply, before.revising == nil, !new.isEmpty else { return nil }
        let all = before.instructions + [new]
        replyTasks[place]?.cancel()
        let task = Task {
            var round = before
            round.problem = nil
            do {
                let kern = try await quelle.kern()
                let source = try await kern.assistentEinstellung()
                guard let author = origin(source) else { throw AssistantError.Off }
                guard !Task.isCancelled else { return }
                round.revising = runningSentence(T.revisingReply, source)
                change(place) { $0.reply = .reply(round) }
                let text = try await kern.assistentAntwortUeberarbeiten(
                    ordnerId: place.folderId, threadId: place.threadId, nachrichtId: before.reply.answered,
                    entwurf: before.reply.text, anweisungen: all
                )
                round = ReplyRound(reply: SuggestedReply(text: text, origin: author, answered: before.reply.answered), instructions: all)
            } catch {
                round.revising = nil
                round.problem = Self.revisionNotice(error)
            }
            // Closed while running: the answer is dropped.
            guard !Task.isCancelled else { return }
            change(place) { $0.reply = .reply(round) }
        }
        replyTasks[place] = task
        return task
    }

    /// „Too long“ is about all of the round here, not about the conversation alone.
    private static func revisionNotice(_ error: any Error) -> AssistantNotice {
        if case let AssistantError.TooLong(chars, limit) = error {
            return .failed(T.reviseTooLong(Int(chars), Int(limit)), settings: false)
        }
        return AssistantNotice(error)
    }

    @discardableResult
    func suggestFolder(_ place: ConversationPlace) -> Task<Void, Never> {
        folderTasks[place]?.cancel()
        let task = Task {
            let result = await ask(place, \.folder, T.suggestingFolder) { kern, origin in
                guard let folder = try await kern.assistentOrdnerVorschlagen(ordnerId: place.folderId, threadId: place.threadId) else {
                    return .noFolder(origin: origin)
                }
                return .folder(id: folder.folderId, name: folder.name, origin: origin)
            }
            guard !Task.isCancelled else { return }
            change(place) { $0.folder = result }
        }
        folderTasks[place] = task
        return task
    }

    func closeReply(_ place: ConversationPlace) {
        replyTasks.removeValue(forKey: place)?.cancel()
        change(place) { $0.reply = nil }
        forget(place)
    }

    func closeFolder(_ place: ConversationPlace) {
        folderTasks.removeValue(forKey: place)?.cancel()
        change(place) { $0.folder = nil }
        forget(place)
    }

    private func ask(
        _ place: ConversationPlace,
        _ card: WritableKeyPath<ConversationSuggestions, Suggestion?>,
        _ sentence: (String) -> String,
        _ request: (any KernDienst, String) async throws -> Suggestion
    ) async -> Suggestion? {
        do {
            let kern = try await quelle.kern()
            let source = try await kern.assistentEinstellung()
            guard let author = origin(source) else { return nil }
            guard !Task.isCancelled else { return nil }
            change(place) { $0[keyPath: card] = .running(runningSentence(sentence, source)) }
            return try await request(kern, author)
        } catch {
            return .trouble(AssistantNotice(error))
        }
    }

    private func change(_ place: ConversationPlace, _ how: (inout ConversationSuggestions) -> Void) {
        var new = shown[place] ?? ConversationSuggestions()
        how(&new)
        shown[place] = new == ConversationSuggestions() ? nil : new
    }

    /// Only the core's memory; it goes with the app anyway.
    private func forget(_ place: ConversationPlace) {
        Task { [quelle] in
            try? await quelle.kern().assistentLageVergessen(ordnerId: place.folderId, threadId: place.threadId)
        }
    }
}

/// The suggested reply, and the field that has it revised. It becomes a draft
/// only by the tap on the button.
struct ReplyCard: View {
    let reply: Suggestion
    let revise: (String) -> Void
    let open: () -> Void
    let openSettings: () -> Void
    let close: () -> Void

    var body: some View {
        switch reply {
        case let .running(sentence):
            RunningCard(sentence: sentence, close: close)
        case let .reply(round):
            ReplyRoundCard(round: round, revise: revise, open: open, openSettings: openSettings, close: close)
        case let .trouble(notice):
            AssistantNoticeCard(notice: notice, openSettings: openSettings, close: close)
        case .folder, .noFolder:
            EmptyView()
        }
    }
}

private struct ReplyRoundCard: View {
    let round: ReplyRound
    let revise: (String) -> Void
    let open: () -> Void
    let openSettings: () -> Void
    let close: () -> Void
    @State private var instruction = ""
    @Environment(\.farben) private var farben

    private var free: Bool { round.revising == nil }
    private var blank: Bool { instruction.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    var body: some View {
        AssistantCard {
            VStack(alignment: .leading, spacing: 10) {
                AssistantCardHead(name: T.replySuggestion, origin: round.reply.origin, close: close)
                Text(round.reply.text)
                    .foregroundStyle(farben.text)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                    .opacity(free ? 1 : 0.5)
                    .accessibilityIdentifier("antwortvorschlagText")
                if !round.instructions.isEmpty {
                    quiet(T.revisedBy(round.instructions.joined(separator: " · ")))
                        .accessibilityIdentifier("eingearbeitet")
                }
                if let sentence = round.revising {
                    AssistantRunning(sentence: sentence)
                }
                if let problem = round.problem {
                    AssistantNoticeBody(notice: problem, openSettings: openSettings)
                }
                TextField(T.reviseReplyPlaceholder, text: $instruction, axis: .vertical)
                    .lineLimit(2...4)
                    .textFieldStyle(.roundedBorder)
                    .disabled(!free)
                    .accessibilityIdentifier("antwortAendernFeld")
                Button(T.reviseReply) { revise(instruction) }
                    .buttonStyle(.bordered)
                    .disabled(!free || blank)
                    .accessibilityIdentifier("antwortAendern")
                Button(T.openAsReply, action: open)
                    .buttonStyle(.borderedProminent)
                    .disabled(!free)
                    .accessibilityIdentifier("alsAntwortOeffnen")
                quiet(T.replySuggestionReady)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("antwortvorschlag")
        // Worked in: the field is free for the next one. After an error it stays.
        .onChange(of: round.instructions) { instruction = "" }
    }

    private func quiet(_ text: String) -> some View {
        Text(text)
            .font(.caption)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }
}

/// The suggested folder. Only the tap on the button moves the conversation.
struct FolderCard: View {
    let folder: Suggestion
    let move: (_ folderId: String, _ name: String) -> Void
    let openSettings: () -> Void
    let close: () -> Void

    var body: some View {
        switch folder {
        case let .running(sentence):
            RunningCard(sentence: sentence, close: close)
        case let .folder(id, name, origin):
            card(origin) {
                Button(T.moveToFolderNamed(name)) { move(id, name) }
                    .buttonStyle(.borderedProminent)
                    .accessibilityIdentifier("inOrdnerVerschieben")
            }
        case let .noFolder(origin):
            card(origin) { Text(T.noFittingFolder) }
        case let .trouble(notice):
            AssistantNoticeCard(notice: notice, openSettings: openSettings, close: close)
        case .reply:
            EmptyView()
        }
    }

    private func card(_ origin: String, @ViewBuilder content: () -> some View) -> some View {
        AssistantCard {
            VStack(alignment: .leading, spacing: 8) {
                AssistantCardHead(name: T.folderSuggestion, origin: origin, close: close)
                content()
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("ordnervorschlag")
    }
}

private struct RunningCard: View {
    let sentence: String
    let close: () -> Void

    var body: some View {
        AssistantCard {
            HStack(alignment: .top, spacing: 8) {
                AssistantRunning(sentence: sentence)
                Spacer(minLength: 8)
                AssistantCloseButton(close: close)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("vorschlagLaeuft")
    }
}
