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

/// What a conversation shows of a suggested reply or folder.
enum Suggestion: Equatable {
    /// Who is doing what.
    case running(String)
    case reply(SuggestedReply)
    /// `name` is the folder's whole path.
    case folder(id: String, name: String, origin: String)
    case noFolder(origin: String)
    case trouble(AssistantNotice)
}

struct ConversationSuggestions: Equatable {
    var reply: Suggestion?
    var folder: Suggestion?
}

/// The message a reply answers: the last one from somebody else.
func messageToAnswer(_ messages: [MessageInfo]) -> MessageInfo? {
    messages.last { !$0.fromMe }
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
    /// The conversation in front of the person, with the message to answer there.
    @ObservationIgnored private var inFront: (place: ConversationPlace, toAnswer: @MainActor () -> String?)?

    init(quelle: any KernQuelle) {
        self.quelle = quelle
    }

    /// The screen of `place` is in front; `toAnswer` is asked when a reply arrives.
    func enter(_ place: ConversationPlace, toAnswer: @escaping @MainActor () -> String?) {
        inFront = (place, toAnswer)
    }

    func leave(_ place: ConversationPlace) {
        if inFront?.place == place { inFront = nil }
    }

    /// Asks for a reply to `answered`. If the person is still in the
    /// conversation when it arrives, `open` opens it; otherwise the card waits.
    @discardableResult
    func suggestReply(_ place: ConversationPlace, answered: String, open: @escaping @MainActor (SuggestedReply) -> Void) -> Task<Void, Never> {
        replyTasks[place]?.cancel()
        let task = Task {
            let result = await ask(place, \.reply, T.suggestingReply) { kern, origin in
                let text = try await kern.assistentAntwortVorschlagen(ordnerId: place.folderId, threadId: place.threadId)
                return .reply(SuggestedReply(text: text, origin: origin, answered: answered))
            }
            // Closed or asked again while running: the answer is dropped.
            guard !Task.isCancelled else { return }
            guard case let .reply(reply)? = result, let here = inFront, here.place == place else {
                change(place) { $0.reply = result }
                return
            }
            show(reply, at: place, toAnswer: here.toAnswer(), open: open)
        }
        replyTasks[place] = task
        return task
    }

    /// „Als Antwort öffnen“: opens the reply, or says that a newer message came.
    func openReply(_ place: ConversationPlace, toAnswer: String?, open: (SuggestedReply) -> Void) {
        guard case let .reply(reply)? = shown[place]?.reply else { return }
        show(reply, at: place, toAnswer: toAnswer, open: open)
    }

    /// The model may have answered a message that is no longer the last one.
    private func show(_ reply: SuggestedReply, at place: ConversationPlace, toAnswer: String?, open: (SuggestedReply) -> Void) {
        guard reply.answered == toAnswer else {
            change(place) { $0.reply = .trouble(.failed(T.replySuggestionOutdated, settings: false)) }
            return
        }
        closeReply(place)
        open(reply)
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

/// The waiting reply. It becomes a draft only by the tap on the button.
struct ReplyCard: View {
    let reply: Suggestion
    let open: () -> Void
    let openSettings: () -> Void
    let close: () -> Void

    var body: some View {
        switch reply {
        case let .running(sentence):
            RunningCard(sentence: sentence, close: close)
        case let .reply(reply):
            AssistantCard {
                VStack(alignment: .leading, spacing: 8) {
                    AssistantCardHead(name: T.replySuggestion, origin: reply.origin, close: close)
                    Text(T.replySuggestionReady)
                        .font(.subheadline)
                        .fixedSize(horizontal: false, vertical: true)
                    Button(T.openAsReply, action: open)
                        .buttonStyle(.borderedProminent)
                        .accessibilityIdentifier("alsAntwortOeffnen")
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("antwortvorschlag")
        case let .trouble(notice):
            AssistantNoticeCard(notice: notice, openSettings: openSettings, close: close)
        case .folder, .noFolder:
            EmptyView()
        }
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
