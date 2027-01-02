import Foundation
import SwiftUI
import Testing
import UIKit
@preconcurrency import RustyMailKern
@testable import RustyMail

/// The titles of the compose form and of the preview are readable in full on
/// the smallest iPhone the app runs on (#11862). Measured on the real screens:
/// the width the navigation bar gives the title against the width it needs.
/// The language is that of the test run.
@MainActor
@Suite("Titles fit on a small iPhone", .serialized)
struct TitlesFitTests {
    /// iPhone SE and mini.
    private static let phone = CGSize(width: 375, height: 667)
    /// A sheet of half height floats 8 points inside the edges since iOS 26.
    private static let halfSheet = CGSize(width: 359, height: 400)

    let attrappe = Attrappe()

    @Test(arguments: [ComposeKind.reply, .replyAll, .forward, .new])
    func composeForm(kind: ComposeKind) async throws {
        let title = switch kind {
        case .reply, .replyAll: T.reply
        case .forward: T.forward
        case .new: T.newMailTitle
        }
        await template(kind)
        let screen = SchreibenBildschirm(umgebung: umgebung(), auftrag: .vorlage(kontoId: "k", art: kind, bezugNachrichtId: nil))
        try await expectFits(title, screen, Self.phone)
    }

    @Test(arguments: [false, true])
    func previewOfARevision(rephrased: Bool) async throws {
        await template(.reply)
        let quelle = FesteQuelle(attrappe: attrappe)
        let form = SchreibenModell(quelle: quelle, auftrag: .vorlage(kontoId: "k", art: .reply, bezugNachrichtId: nil))
        let preview = WritingAssistant.Preview(
            rephrased: rephrased, origin: "Ollama", old: "past", new: "passt",
            pieces: textDiff(old: "past", new: "passt"), lost: 0, selection: nil
        )
        let sheet = WritingSheet(panel: .preview(preview), writing: WritingAssistant(quelle: quelle, draft: form), umgebung: umgebung())
        try await expectFits(rephrased ? T.rephrase : T.proofread, sheet, Self.halfSheet)
    }

    // MARK: Helpers

    private func expectFits(_ title: String, _ screen: some View, _ size: CGSize) async throws {
        let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        window.frame = CGRect(origin: .zero, size: size)
        window.rootViewController = UIHostingController(rootView: screen)
        window.isHidden = false
        defer { window.isHidden = true }
        // The buttons come in with an animation; the title gives way to them.
        try await Task.sleep(for: .seconds(1))
        var label: UILabel?
        for _ in 0..<50 where label == nil {
            try await Task.sleep(for: .milliseconds(100))
            label = Self.all(UILabel.self, in: window).first { $0.text == title }
        }
        let shown = try #require(label, "no title „\(title)“")
        let needed = shown.sizeThatFits(CGSize(width: CGFloat.infinity, height: .infinity)).width
        #expect(shown.bounds.width >= needed - 0.5, "„\(title)“ is cut off: \(shown.bounds.width) of \(needed) points")
    }

    private static func all<V: UIView>(_ type: V.Type, in view: UIView) -> [V] {
        view.subviews.flatMap { ([$0 as? V].compactMap(\.self)) + all(type, in: $0) }
    }

    private func umgebung() -> Umgebung {
        let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        return Umgebung(
            quelle: FesteQuelle(attrappe: attrappe), ereignisse: Ereignisse(),
            darstellung: Darstellung(datei: folder.appending(path: "darstellung")), reading: ReadingPreferences(folder: folder),
            areaFilter: AreaFilterChoice(folder: folder)
        )
    }

    private func template(_ kind: ComposeKind) async {
        await attrappe.aendern {
            $0.vorlage = ComposeTemplate(
                accountId: "k", kind: kind, draftId: "e1", signature: nil, htmlSignature: false, formatted: true,
                referenceLocalId: nil, to: [], cc: [], subject: "", quote: nil, attachments: []
            )
        }
    }
}
