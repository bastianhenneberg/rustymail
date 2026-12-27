import Observation
import SwiftUI
@preconcurrency import RustyMailKern

/// „Papierkorb leeren“ (#12027): counts at the server, asks, deletes exactly
/// what was counted. The core does the work; the list follows its events.
@MainActor
@Observable
final class EmptyTrash {
    enum Step: Equatable {
        case idle
        /// The server is being asked how many there are.
        case counting(folderId: String)
        case asking(TrashContents)
        case running(folderId: String, done: UInt32, total: UInt32)

        var busy: Bool {
            switch self {
            case .counting, .running: true
            case .idle, .asking: false
            }
        }

        var folderId: String? {
            switch self {
            case .idle: nil
            case let .asking(contents): contents.folderId
            case let .counting(folderId), let .running(folderId, _, _): folderId
            }
        }
    }

    private(set) var step = Step.idle
    /// One sentence for the bar at the bottom, once.
    var message: String?
    private let source: any KernQuelle

    init(source: any KernQuelle) {
        self.source = source
    }

    /// What the question counts; `nil` while there is none.
    var asked: TrashContents? {
        if case let .asking(contents) = step { contents } else { nil }
    }

    /// The button. `stillShown`: whether the person is still in this folder
    /// when the server has answered.
    func ask(_ folderId: String, stillShown: () -> Bool) async {
        guard !step.busy else { return }
        step = .counting(folderId: folderId)
        do {
            let contents = try await source.kern().trashContents(folderId: folderId)
            if !stillShown() {
                step = .idle
            } else if contents.count == 0 {
                say(T.trashAlreadyEmpty)
            } else {
                step = .asking(contents)
            }
        } catch {
            say(T.trashNotEmptied(errorText(error)))
        }
    }

    /// „Abbrechen“, or another folder: The question goes, work goes on.
    func dismiss() {
        if !step.busy { step = .idle }
    }

    /// Deletes what the question counted; `true` when the core was asked to.
    func confirm(_ contents: TrashContents) async -> Bool {
        guard !step.busy else { return false }
        step = .running(folderId: contents.folderId, done: 0, total: contents.count)
        do {
            let result = try await source.kern().emptyTrash(contents: contents)
            say(result.left == 0
                ? T.trashEmptied
                : T.trashNotFullyEmptied(Int(result.left), Int(result.total), result.reason ?? ""))
        } catch {
            say(T.trashNotEmptied(errorText(error)))
        }
        return true
    }

    func progress(_ folderId: String, _ done: UInt32, _ total: UInt32) {
        guard case let .running(running, _, _) = step, running == folderId else { return }
        step = .running(folderId: folderId, done: done, total: total)
    }

    private func say(_ text: String) {
        step = .idle
        message = text
    }
}

extension PostfachModell {
    /// The folder shown is the trash of its account, which the core finds by
    /// role or name (`folder_for_role`).
    var showsTrash: Bool {
        guard let ordnerId else { return false }
        return folderForRole(folders: ordner, role: .trash)?.id == ordnerId
    }

    /// Nothing in an empty trash; a filter can hide everything although there is something.
    var trashBarVisible: Bool {
        showsTrash && (!zeilen.isEmpty || filter != .all || (emptyTrash.step.busy && emptyTrash.step.folderId == ordnerId))
    }

    func askEmptyTrash() async {
        guard showsTrash, let ordnerId else { return }
        await emptyTrash.ask(ordnerId) { self.ordnerId == ordnerId }
    }

    func confirmEmptyTrash(_ contents: TrashContents) async {
        if await emptyTrash.confirm(contents) { await neuLesen() }
    }
}

/// Above the list of the trash: the button, or how far emptying is.
struct TrashBar: View {
    let modell: PostfachModell
    /// Called before anything is deleted.
    let confirmed: (TrashContents) -> Void
    @Environment(\.farben) private var farben

    var body: some View {
        HStack(spacing: 12) {
            if let progress {
                ProgressView()
                Text(progress)
                    .font(.subheadline)
                    .foregroundStyle(farben.gedaempft)
                    .accessibilityIdentifier("trashProgress")
            } else {
                Button(T.emptyTrash, systemImage: "trash", role: .destructive) {
                    Task { await modell.askEmptyTrash() }
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                // Only one at a time, also across accounts.
                .disabled(modell.emptyTrash.step.busy)
                .accessibilityIdentifier("emptyTrash")
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 6)
        .frame(maxWidth: .infinity, alignment: .leading)
        // Opaque: The rows scroll through below.
        .background(farben.grund ?? Color(uiColor: .systemBackground))
        .alert(
            question,
            isPresented: Binding(
                get: { modell.emptyTrash.asked != nil },
                set: { if !$0 { modell.emptyTrash.dismiss() } }
            ),
            presenting: modell.emptyTrash.asked
        ) { contents in
            Button(T.deletePermanently, role: .destructive) { confirmed(contents) }
            Button(T.cancel, role: .cancel) {}
        } message: { _ in
            Text(T.emptyTrashWarning)
        }
    }

    private var question: String {
        T.emptyTrashQuestion(Int(modell.emptyTrash.asked?.count ?? 0))
    }

    private var progress: String? {
        let step = modell.emptyTrash.step
        guard step.folderId == modell.ordnerId else { return nil }
        return switch step {
        case .counting: T.trashCounting
        case .running(_, 0, _): T.trashEmptying
        case let .running(_, done, total): T.trashEmptyingProgress(Int(done), Int(total))
        case .idle, .asking: nil
        }
    }
}
