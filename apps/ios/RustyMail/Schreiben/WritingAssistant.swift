import Foundation
import Observation
@preconcurrency import RustyMailKern

/// The draft as the assistant sees it: formatted or plain, always a document.
@MainActor
protocol WritingDraft: AnyObject {
    /// `nil` as long as the draft is not there.
    var accountId: String? { get }
    func document() -> ComposeDocument
    /// What is selected; `nil` for the whole own text.
    func selection() -> DocumentRange?
    /// Puts the revised document in, as one step that can be undone.
    func replace(_ document: ComposeDocument)
}

/// „Rechtschreibung“ and „Umformulieren“ in the compose form, as on the
/// desktop (A1): at the push of a button, ending in a preview. Only the own
/// text goes out, never quote or signature. **Nothing here sends a mail**;
/// `AssistantCallSitesTests` holds that fast.
@MainActor
@Observable
final class WritingAssistant {
    /// Nothing is changed yet; only „Übernehmen“ does that.
    struct Preview: Equatable {
        /// Rephrased: old and new one below the other. Proofread: in the running text.
        let rephrased: Bool
        let origin: String
        let old: String
        let new: String
        let pieces: [DiffPiece]
        /// In how many places formatting is lost.
        let lost: Int
        let selection: DocumentRange?
    }

    /// What the sheet shows.
    enum Panel: Equatable {
        case running(String)
        case preview(Preview)
        case trouble(AssistantNotice)
        /// A plain sentence: nothing found, nothing to do.
        case note(String)
    }

    /// A source is chosen: the buttons are there.
    private(set) var available = false
    private(set) var panel: Panel?

    private let quelle: any KernQuelle
    private let draft: any WritingDraft
    @ObservationIgnored private var task: Task<Void, Never>?

    init(quelle: any KernQuelle, draft: any WritingDraft) {
        self.quelle = quelle
        self.draft = draft
    }

    /// Reads the source, also again on coming back from the settings.
    func refresh() async {
        guard let source = try? await quelle.kern().assistentEinstellung() else { return }
        available = origin(source) != nil
    }

    @discardableResult
    func proofread() -> Task<Void, Never>? { start(tone: nil) }

    @discardableResult
    func rephrase(_ tone: Tone) -> Task<Void, Never>? { start(tone: tone) }

    /// Closes the sheet; an answer still on its way is dropped.
    func close() {
        task?.cancel()
        panel = nil
    }

    private func start(tone: Tone?) -> Task<Void, Never>? {
        guard let accountId = draft.accountId else { return nil }
        task?.cancel()
        let selection = draft.selection()
        switch ownText(document: draft.document(), selection: selection) {
        case .nothing:
            panel = .note(T.noOwnTextYet)
            return nil
        case .notOwn:
            panel = .note(T.selectionNotOwnText)
            return nil
        case let .found(text):
            let new = Task {
                let result = await answer(accountId, text, selection, tone)
                if !Task.isCancelled { panel = result }
            }
            task = new
            return new
        }
    }

    private func answer(_ accountId: String, _ old: String, _ selection: DocumentRange?, _ tone: Tone?) async -> Panel? {
        do {
            let kern = try await quelle.kern()
            let source = try await kern.assistentEinstellung()
            guard let author = origin(source), !Task.isCancelled else { return nil }
            panel = .running(runningSentence(tone == nil ? T.proofreading : T.rephrasing, source))
            let new = if let tone {
                try await kern.assistentUmformulieren(kontoId: accountId, text: old, ton: tone)
            } else {
                try await kern.assistentRechtschreibung(kontoId: accountId, text: old)
            }
            return preview(old, new, selection, author, rephrased: tone != nil)
        } catch let AssistantError.TooLong(chars, limit) {
            // About the own text here, not about a conversation.
            return .trouble(.failed(T.ownTextTooLong(Int(chars), Int(limit)), settings: false))
        } catch {
            return .trouble(AssistantNotice(error))
        }
    }

    private func preview(_ old: String, _ new: String, _ selection: DocumentRange?, _ origin: String, rephrased: Bool) -> Panel {
        guard new != old else { return .note(rephrased ? T.nothingRephrased : T.noMistakesFound) }
        guard let revised = reviseDocument(document: draft.document(), selection: selection, old: old, new: new) else {
            return .note(T.textChangedSince)
        }
        return .preview(Preview(
            rephrased: rephrased,
            origin: origin,
            old: old,
            new: new,
            pieces: textDiff(old: old, new: new),
            lost: Int(revised.lost),
            selection: selection
        ))
    }

    /// „Übernehmen“: the only place where a revision gets into the text.
    func adopt() {
        guard case let .preview(preview)? = panel else { return }
        guard let revised = reviseDocument(document: draft.document(), selection: preview.selection, old: preview.old, new: preview.new) else {
            panel = .note(T.textChangedSince)
            return
        }
        draft.replace(revised.document)
        panel = nil
    }
}

// „Nur Text“ for the assistant: the core knows documents, so the text goes
// there as one (every line a block) and only changed lines come back.

/// `text` with the lines `revised` changed; all others stay as they are.
func revisedPlainText(_ text: String, _ revised: ComposeDocument) -> String {
    let before = composeDocumentFromText(text: text).blocks
    let lines = text.components(separatedBy: "\n")
    guard before.count == lines.count, revised.blocks.count == lines.count else {
        return composeDocumentToText(document: revised)
    }
    return lines.indices.map { i in
        revised.blocks[i] == before[i] ? lines[i] : revised.blocks[i].runs.map(\.text).joined()
    }.joined(separator: "\n")
}

/// The gaps `[…]` of a plain text, as they stand there.
func plainGaps(_ text: String) -> [String] {
    guard text.contains("[") else { return [] }
    return documentGaps(document: composeDocumentFromText(text: text)).map(\.text)
}
