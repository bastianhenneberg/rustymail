import Foundation
import Testing

/// Nothing the assistant does sends a mail, and only a tap moves one. Held
/// fast on the source, as on the desktop and Android: a new caller of either
/// has to be written down here.
@Suite("Assistant: call sites")
struct AssistantCallSitesTests {
    /// Everything the assistant consists of.
    private static let assistant: Set = [
        "AssistantNotice.swift", "AssistantText.swift", "Suggestions.swift", "Summary.swift",
        "WritingAssistant.swift", "WritingViews.swift",
    ]
    /// Every way in the app or the core that moves a conversation.
    private static let moves = [
        "gespraecheVerschieben", "umziehen", "schlummern", "verschieben", "archivieren", "loeschen",
    ]

    private let sources: [String: String]

    init() throws {
        let app = URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent().appending(path: "RustyMail")
        var sources: [String: String] = [:]
        for case let file as URL in FileManager.default.enumerator(at: app, includingPropertiesForKeys: nil) ?? .init()
            where file.pathExtension == "swift" {
            sources[file.lastPathComponent] = try Self.code(String(contentsOf: file, encoding: .utf8))
        }
        self.sources = sources
    }

    @Test func noWayFromASuggestionToSending() {
        #expect(sources.count >= 60, "only \(sources.count) files read")
        // The core sends for one single caller.
        #expect(Self.callers(sources, "entwurfSenden") == ["SchreibenModell.swift": 1])
        // That one is called by the button and by „Nein, noch einmal senden“.
        #expect(Self.callers(sources, "senden") == ["SchreibenModell.swift": 1, "SchreibenBildschirm.swift": 1])
        #expect(sources["SchreibenBildschirm.swift"]?.contains("Sendeknopf { Task { await modell.senden() } }") == true)
    }

    @Test func onlyTheTapMoves() {
        let assistant = sources.filter { Self.assistant.contains($0.key) }
        #expect(Set(assistant.keys) == Self.assistant)
        for call in Self.moves + ["senden", "entwurfSenden"] {
            #expect(Self.callers(assistant, call) == [:], "\(call)")
        }
        // The conversation: the picked folder, spam, and the suggested one.
        let screen = sources["GespraechBildschirm.swift"] ?? ""
        #expect(Self.callers(["": screen], "modell.verschieben") == ["": 3])
        let handler = screen.components(separatedBy: "private func moveToSuggested(").last?.components(separatedBy: "private func ").first
        #expect(handler?.contains("modell.verschieben(") == true)
        #expect(screen.components(separatedBy: "move: moveToSuggested").count == 2)
        #expect(sources["Suggestions.swift"]?.contains("Button(T.moveToFolderNamed(name)) { move(id, name) }") == true)
        #expect(Self.callers(assistant, "move") == ["Suggestions.swift": 1])
    }

    /// The counter-proof: a planted call is found, a comment and a declaration are not.
    @Test func aPlantedCallIsFound() {
        let planted = [
            "A.swift": Self.code("func f() { kern.entwurfSenden(entwurfId: id) }"),
            "B.swift": Self.code("// kern.entwurfSenden(x)\n/* entwurfSenden(1) */\nfunc entwurfSenden(entwurfId: String)"),
        ]
        #expect(Self.callers(planted, "entwurfSenden") == ["A.swift": 1])
    }

    private static func code(_ source: String) -> String {
        source
            .replacing(#/\/\*(?s:.*?)\*\//#, with: "")
            .replacing(#/\/\/[^\n]*/#, with: "")
    }

    private static func callers(_ sources: [String: String], _ what: String) -> [String: Int] {
        let name = NSRegularExpression.escapedPattern(for: what)
        guard let call = try? NSRegularExpression(pattern: "(?<!func )\\b\(name)\\(") else { return [:] }
        return sources
            .mapValues { call.numberOfMatches(in: $0, range: NSRange($0.startIndex..., in: $0)) }
            .filter { $0.value > 0 }
    }
}
